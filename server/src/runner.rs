//! Carries out one task.
//!
//! Each file gets its own `BatchRvt.exe` process, so a crash or hang only affects that file.
//! `BatchRvt.exe` exits normally even when a script fails, so the outcome is taken from the
//! events the wrapper script writes, never from the exit code.
//! Here is the run as a whole; `runner/` has the files shared between Revit instances, one
//! attempt at one file, and the scripts which run outside Revit.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use anyhow::Result;
use futures_util::future::join_all;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use self::files::Files;
use self::outside::{find_files, run_python};
use crate::context;
use crate::report::{FileReport, FileState, Report, RunState};
use crate::slots::{Places, Slots};
use crate::task::Task;

mod attempt;
mod files;
mod outside;

const POLL_INTERVAL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone)]
pub struct RunnerConfig {
    pub batchrvt: PathBuf,
    /// `server/scripts/task_wrapper.py`.
    pub wrapper_script: PathBuf,
    /// Extra command line for Revit, e.g. `/viewer`.
    pub revit_arguments: Option<String>,
    /// Runs a task's `after` scripts, e.g. IronPython's `ipy.exe`.
    pub python: Option<PathBuf>,
    /// The most Revit instances a run may use at once.
    pub max_instances: u32,
    /// How long after one instance the next is started.
    pub instance_stagger: Duration,
}

/// Read by `revit_process.py` and passed on to `Revit.exe`.
pub const REVIT_ARGUMENTS_VARIABLE: &str = "BATCHRVT__REVIT_ARGUMENTS";

/// Where the output of the `before` scripts goes, inside the run folder.
pub const BEFORE_LOG: &str = "before.log";
/// Where the output of the `after` scripts goes, inside the run folder.
pub const AFTER_LOG: &str = "after.log";

/// Where the output of a file list script goes.
pub const LIST_LOG: &str = "list.log";

/// Runs a task to the end, keeping `report.json` in `run_folder` up to date.
///
/// `run_folder` must be new or empty, so events from an earlier run are never read.
pub async fn run(
    config: &RunnerConfig,
    task: &Task,
    run_folder: &Path,
    cancel: &CancellationToken,
) -> Result<Report> {
    run_observed(config, task, run_folder, cancel, &|_| {}).await
}

/// As [`run`], calling `on_change` whenever the report changes.
pub async fn run_observed(
    config: &RunnerConfig,
    task: &Task,
    run_folder: &Path,
    cancel: &CancellationToken,
    on_change: &(dyn Fn(&Report) + Send + Sync),
) -> Result<Report> {
    let slots = Slots::new(config.max_instances, Default::default());
    let places = slots.reserve(task.instances);
    run_in_slots(config, task, run_folder, cancel, on_change, &slots, places).await
}

/// As [`run_observed`], for a run which shares the machine with others: `places` are those
/// taken for it in `slots`, one for each instance of Revit. None for a gathering run.
pub async fn run_in_slots(
    config: &RunnerConfig,
    task: &Task,
    run_folder: &Path,
    cancel: &CancellationToken,
    on_change: &(dyn Fn(&Report) + Send + Sync),
    slots: &Slots,
    mut places: Option<Places>,
) -> Result<Report> {
    let run_folder = std::path::absolute(run_folder)?;
    std::fs::create_dir_all(&run_folder)?;
    anyhow::ensure!(
        std::fs::read_dir(&run_folder)?.next().is_none(),
        "run folder is not empty: {}",
        run_folder.display()
    );
    std::fs::write(
        run_folder.join("task.json"),
        serde_json::to_vec_pretty(task)?,
    )?;

    let deadline = task
        .timeouts
        .task_s
        .map(|s| Instant::now() + Duration::from_secs(s));
    let mut report = Report {
        task: task.name.clone(),
        state: RunState::Running,
        message: None,
        files: Vec::new(),
        output_folder: None,
        library_commit: None,
        chain: task.context.as_ref().and_then(|c| c.chain.clone()),
    };
    publish(&report, &run_folder, on_change);

    // From here a project's task runs copies of its scripts.
    let mut task = task.clone();
    let mut context_file = None;
    if let Some(context) = task.context.clone() {
        match context::prepare(&task, &context, &run_folder) {
            Ok(prepared) => {
                task = prepared.task;
                // for `import rbp`
                if let Some(folder) = config.wrapper_script.parent() {
                    task.python_path.push(folder.to_path_buf());
                }
                report.output_folder = Some(prepared.output_folder);
                report.library_commit = prepared.library_commit;
                context_file = Some(run_folder.join(context::CONTEXT_FILE));
            }
            Err(error) => {
                report.message = Some(format!("{error:#}"));
                return finish(report, RunState::Error, &run_folder, on_change);
            }
        }
    }
    let task = &task;
    let context_file = context_file.as_deref();

    // Better to say so now than after the files have been processed.
    if !(task.before.is_empty() && task.after.is_empty()) && config.python.is_none() {
        report.message =
            Some("the task has `before` or `after` scripts, but no Python was given".into());
        return finish(report, RunState::Error, &run_folder, on_change);
    }

    let outside = Outside {
        config,
        task,
        run_folder: &run_folder,
        context_file,
        cancel,
        on_change,
    };
    if !task.before.is_empty() {
        let ran = outside
            .scripts(&task.before, BEFORE_LOG, &mut report, deadline)
            .await;
        if let Err(error) = ran {
            report.message = Some(error);
            let state = if cancel.is_cancelled() {
                RunState::Cancelled
            } else {
                RunState::Error
            };
            return outside.stopped_early(report, state).await;
        }
    }

    let resolved = tokio::select! {
        files = find_files(config, task, &run_folder, context_file, deadline, cancel) => files,
        _ = cancel.cancelled() => return finish(report, RunState::Cancelled, &run_folder, on_change),
        _ = sleep_until(deadline) => return outside.stopped_early(report, RunState::TimedOut).await,
    };
    match resolved {
        // A gather which finds nothing still hands on its empty list.
        Ok(files) if files.is_empty() && !task.gather => {
            report.message = Some("no files to process".into());
            return outside.stopped_early(report, RunState::NothingToDo).await;
        }
        Ok(files) => report.files = files.into_iter().map(FileReport::pending).collect(),
        Err(error) => {
            report.message = Some(format!("{error:#}"));
            return outside.stopped_early(report, RunState::Error).await;
        }
    }
    publish(&report, &run_folder, on_change);

    if task.gather {
        let written = report.output_folder.as_ref().map(|folder| {
            let paths = report.files.iter().map(|f| f.path.display().to_string());
            let text: String = paths.map(|p| p + "\n").collect();
            std::fs::write(folder.join(context::GATHERED_FILE), text)
        });
        for file in &mut report.files {
            file.state = FileState::Succeeded;
        }
        report.message = Some(format!("gathered {} files", report.files.len()));
        let state = match written {
            Some(Ok(())) => RunState::Succeeded,
            _ => {
                report.message = Some("the list of files could not be written".into());
                RunState::Error
            }
        };
        return finish(report, state, &run_folder, on_change);
    }

    let count = report.files.len();
    let instances = places.as_ref().map_or(1, Places::count).min(count);
    if let Some(places) = &mut places {
        places.keep(instances);
    }
    let files = Files {
        config,
        task,
        run_folder: &run_folder,
        context_file,
        deadline,
        cancel,
        on_change,
        report: Mutex::new(report),
        next: AtomicUsize::new(0),
        aborted: AtomicBool::new(false),
        slots,
        no_more: CancellationToken::new(),
    };
    join_all((0..instances).map(|_| files.work())).await;

    let aborted = files.aborted.load(Ordering::SeqCst);
    let mut report = files.report.into_inner().unwrap_or_else(|e| e.into_inner());
    let unstarted = report.files.iter().any(|f| f.state == FileState::Pending);
    let stopped = if aborted {
        Some(RunState::Aborted)
    } else if unstarted && cancel.is_cancelled() {
        Some(RunState::Cancelled)
    } else if unstarted && deadline.is_some_and(|d| Instant::now() >= d) {
        Some(RunState::TimedOut)
    } else {
        None
    };

    for file in &mut report.files {
        if file.state == FileState::Pending {
            file.state = FileState::Skipped;
        }
    }
    let any_succeeded = report.files.iter().any(|f| f.state == FileState::Succeeded);
    let mut after_failed = false;
    let wanted = task.after_always || (stopped.is_none() && any_succeeded);
    if wanted && !task.after.is_empty() && !cancel.is_cancelled() {
        // one which always runs is not cut off by the run's own time limit
        let limit = deadline.filter(|_| !task.after_always);
        if let Err(error) = outside.after(&mut report, limit).await {
            report.message = Some(error);
            after_failed = true;
        }
    }

    let state = if cancel.is_cancelled() {
        RunState::Cancelled
    } else if !after_failed && report.files.iter().all(|f| f.state == FileState::Succeeded) {
        RunState::Succeeded
    } else if deadline.is_some_and(|d| Instant::now() >= d) {
        RunState::TimedOut
    } else {
        stopped.unwrap_or(RunState::Failed)
    };
    finish(report, state, &run_folder, on_change)
}

/// What the scripts outside Revit are run with.
struct Outside<'a> {
    config: &'a RunnerConfig,
    task: &'a Task,
    run_folder: &'a Path,
    context_file: Option<&'a Path>,
    cancel: &'a CancellationToken,
    on_change: &'a (dyn Fn(&Report) + Send + Sync),
}

impl Outside<'_> {
    /// One after the other, up to the first which fails; its name and fault are returned.
    async fn scripts(
        &self,
        scripts: &[PathBuf],
        log: &str,
        report: &mut Report,
        deadline: Option<Instant>,
    ) -> Result<(), String> {
        for script in scripts {
            let name = script.file_name().unwrap_or_default().to_string_lossy();
            let before = report.message.replace(format!("running {name}"));
            publish(report, self.run_folder, self.on_change);
            report.message = before;
            run_python(
                self.config,
                self.task,
                script,
                &self.run_folder.join(log),
                self.context_file,
                self.task.timeouts.after_s,
                deadline,
                self.cancel,
            )
            .await
            .map_err(|error| format!("{name}: {error:#}"))?;
        }
        Ok(())
    }

    /// The `after` scripts, with the results written for them.
    async fn after(&self, report: &mut Report, deadline: Option<Instant>) -> Result<(), String> {
        std::fs::write(
            self.run_folder.join(context::RESULTS_FILE),
            results(&report.files),
        )
        .map_err(|error| format!("cannot write the results: {error}"))?;
        self.scripts(&self.task.after, AFTER_LOG, report, deadline)
            .await
    }

    /// Ends a run which did not get to its files.
    async fn stopped_early(&self, mut report: Report, state: RunState) -> Result<Report> {
        if self.task.after_always && !self.task.after.is_empty() && !self.cancel.is_cancelled() {
            if let Err(error) = self.after(&mut report, None).await {
                let first = report.message.take();
                report.message = Some(match first {
                    Some(first) => format!("{first}; then {error}"),
                    None => error,
                });
            }
        }
        finish(report, state, self.run_folder, self.on_change)
    }
}

/// A line for each file. The file is last, as a cloud model's line may hold tabs.
fn results(files: &[FileReport]) -> String {
    let line = |f: &FileReport| {
        let state = serde_json::to_value(f.state).unwrap_or_default();
        let message = f.message.as_deref().unwrap_or("");
        format!(
            "{}\t{}\t{}\n",
            state.as_str().unwrap_or(""),
            message.split_whitespace().collect::<Vec<_>>().join(" "),
            f.path.display()
        )
    };
    files.iter().map(line).collect()
}

fn finish(
    mut report: Report,
    state: RunState,
    run_folder: &Path,
    on_change: &(dyn Fn(&Report) + Send + Sync),
) -> Result<Report> {
    report.state = state;
    report.save(run_folder)?;
    on_change(&report);
    Ok(report)
}

/// Saving progress is best effort: Windows can refuse to replace a file which is being read.
/// The final save in [`finish`] is not.
fn publish(report: &Report, run_folder: &Path, on_change: &(dyn Fn(&Report) + Send + Sync)) {
    let _ = report.save(run_folder);
    on_change(report);
}

async fn sleep_until(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline).await,
        None => std::future::pending().await,
    }
}
