//! Carries out one task.
//!
//! Each file gets its own `BatchRvt.exe` process, so a crash or hang only affects that file.
//! `BatchRvt.exe` exits normally even when a script fails, so the outcome is taken from the
//! events the wrapper script writes, never from the exit code.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use futures_util::future::join_all;
use process_wrap::tokio::{ChildWrapper, CommandWrap, KillOnDrop};
use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::context;
use crate::host;
use crate::progress::Tail;
use crate::provider;
use crate::report::{
    Activity, FileReport, FileState, Report, RequestOutcome, RunState, ScriptPosition,
    SessionActivity,
};
use crate::task::{FileSource, OpenMode, Task, Then};

const POLL_INTERVAL: Duration = Duration::from_millis(200);
/// How long processes left behind by BatchRvt may run before they are stopped.
const LEFTOVER_GRACE: Duration = Duration::from_secs(60);
/// They are stopped this soon if no Revit is running, as then there is nothing to wait for.
const LEFTOVER_SETTLE: Duration = Duration::from_secs(5);
const REVIT_CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// Read by `revit_process.py` and passed on to `Revit.exe`.
pub const REVIT_ARGUMENTS_VARIABLE: &str = "BATCHRVT__REVIT_ARGUMENTS";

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

/// Where the output of the `after` scripts goes, inside the run folder.
pub const AFTER_LOG: &str = "after.log";
/// Where the output of a file list script goes.
pub const LIST_LOG: &str = "list.log";
const LIST_TIMEOUT_S: u64 = 600;

/// A line written by the wrapper script.
#[derive(Debug, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum Event {
    Started {
        /// The process id of the Revit running the scripts.
        #[serde(default)]
        pid: Option<u32>,
    },
    Script {
        name: String,
        number: u32,
        count: u32,
    },
    /// A live session is waiting for requests.
    Ready,
    Request {
        number: u32,
    },
    RequestDone {
        number: u32,
        ok: bool,
        #[serde(default)]
        message: String,
    },
    Finished {
        status: Status,
        #[serde(default)]
        message: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Ok,
    Error,
}

struct Attempt {
    state: FileState,
    message: Option<String>,
}

impl Attempt {
    fn new(state: FileState, message: impl Into<Option<String>>) -> Self {
        Self {
            state,
            message: message.into(),
        }
    }
}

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
    if !task.after.is_empty() && config.python.is_none() {
        report.message = Some("the task has `after` scripts, but no Python was given".into());
        return finish(report, RunState::Error, &run_folder, on_change);
    }

    let resolved = tokio::select! {
        files = find_files(config, task, &run_folder, context_file, deadline, cancel) => files,
        _ = cancel.cancelled() => return finish(report, RunState::Cancelled, &run_folder, on_change),
        _ = sleep_until(deadline) => return finish(report, RunState::TimedOut, &run_folder, on_change),
    };
    match resolved {
        // A gather which finds nothing still hands on its empty list.
        Ok(files) if files.is_empty() && !task.gather => {
            report.message = Some("no files to process".into());
            return finish(report, RunState::NothingToDo, &run_folder, on_change);
        }
        Ok(files) => report.files = files.into_iter().map(FileReport::pending).collect(),
        Err(error) => {
            report.message = Some(format!("{error:#}"));
            return finish(report, RunState::Error, &run_folder, on_change);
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
    let instances = (task.instances.min(config.max_instances).max(1) as usize).min(count);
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
    };
    join_all((0..instances).map(|instance| files.work(instance as u32))).await;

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
    if stopped.is_none() && any_succeeded && !cancel.is_cancelled() {
        for script in &task.after {
            let name = script.file_name().unwrap_or_default().to_string_lossy();
            report.message = Some(format!("running {name}"));
            publish(&report, &run_folder, on_change);
            report.message = None;
            let log = run_folder.join(AFTER_LOG);
            let limit = task.timeouts.after_s;
            let ran = run_python(
                config,
                task,
                script,
                &log,
                context_file,
                limit,
                deadline,
                cancel,
            );
            if let Err(error) = ran.await {
                report.message = Some(format!("{name}: {error:#}"));
                after_failed = true;
                break;
            }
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

/// The files of one run, shared by the Revit instances working through them.
struct Files<'a> {
    config: &'a RunnerConfig,
    task: &'a Task,
    run_folder: &'a Path,
    context_file: Option<&'a Path>,
    deadline: Option<Instant>,
    cancel: &'a CancellationToken,
    on_change: &'a (dyn Fn(&Report) + Send + Sync),
    report: Mutex<Report>,
    /// The index of the next file nobody has taken.
    next: AtomicUsize,
    aborted: AtomicBool,
}

impl Files<'_> {
    /// Changes the report and publishes it.
    fn change<T>(&self, change: impl FnOnce(&mut Report) -> T) -> T {
        let mut report = self.report.lock().unwrap_or_else(|e| e.into_inner());
        let result = change(&mut report);
        publish(&report, self.run_folder, self.on_change);
        result
    }

    fn stopping(&self) -> bool {
        self.cancel.is_cancelled()
            || self.deadline.is_some_and(|d| Instant::now() >= d)
            || self.aborted.load(Ordering::SeqCst)
    }

    /// One instance: takes files until there are none left. `instance` counts from 0 and
    /// sets how long it waits first, so that Revit is not started several times at once.
    async fn work(&self, instance: u32) {
        let stagger = self
            .task
            .instance_stagger_s
            .map_or(self.config.instance_stagger, Duration::from_secs);
        let start = Instant::now() + stagger.saturating_mul(instance);
        let count = self.change(|report| report.files.len());
        while Instant::now() < start {
            if self.stopping() || self.next.load(Ordering::SeqCst) >= count {
                return;
            }
            tokio::time::sleep(POLL_INTERVAL.min(start - Instant::now())).await;
        }
        while !self.stopping() {
            let index = self.next.fetch_add(1, Ordering::SeqCst);
            if index >= count {
                break;
            }
            self.one(index).await;
        }
    }

    async fn one(&self, index: usize) {
        let task = self.task;
        let path = self.change(|report| report.files[index].path.clone());
        if !path.is_file() {
            self.change(|report| report.files[index].state = FileState::MissingFile);
        } else {
            for attempt in 1..=task.on_failure.retries.saturating_add(1) {
                let folder = self
                    .run_folder
                    .join(format!("file-{:04}", index + 1))
                    .join(format!("attempt-{attempt}"));
                self.change(|report| {
                    let file = &mut report.files[index];
                    file.state = FileState::Running;
                    file.attempts = attempt;
                    file.log_folder = Some(folder.clone());
                    file.started_ms = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .ok()
                        .map(|d| d.as_millis() as u64);
                    file.message = None;
                    file.activity = Some(Activity::default());
                });

                // A fault in one file must not leave the report saying "running" for ever.
                let mut on_activity = |activity: &Activity| {
                    self.change(|report| report.files[index].activity = Some(activity.clone()));
                };
                let outcome = run_file(
                    self.config,
                    task,
                    &path,
                    &folder,
                    self.context_file,
                    self.deadline,
                    self.cancel,
                    &mut on_activity,
                )
                .await
                .unwrap_or_else(|e| Attempt::new(FileState::NotStarted, format!("{e:#}")));
                let state = outcome.state;
                self.change(|report| {
                    let file = &mut report.files[index];
                    file.state = outcome.state;
                    file.message = outcome.message;
                    file.activity = None;
                });

                let out_of_time = self.deadline.is_some_and(|d| Instant::now() >= d);
                if state == FileState::Succeeded || self.cancel.is_cancelled() || out_of_time {
                    break;
                }
            }
        }
        let failed = self.change(|report| report.files[index].state != FileState::Succeeded);
        if failed && task.on_failure.then == Then::AbortTask && !self.cancel.is_cancelled() {
            self.aborted.store(true, Ordering::SeqCst);
        }
    }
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

/// The task's files, from its script if that is how they are chosen.
async fn find_files(
    config: &RunnerConfig,
    task: &Task,
    run_folder: &Path,
    context_file: Option<&Path>,
    deadline: Option<Instant>,
    cancel: &CancellationToken,
) -> Result<Vec<PathBuf>> {
    if let FileSource::Gathered(from) = &task.files {
        let folder = task.context.as_ref().and_then(|c| c.outputs.get(from));
        let folder = folder.with_context(|| format!("there is no list from {from}"))?;
        let list = std::fs::read_to_string(folder.join(context::GATHERED_FILE))
            .with_context(|| format!("there is no list from {from}"))?;
        return Ok(list.lines().map(PathBuf::from).collect());
    }
    let FileSource::Script(script) = &task.files else {
        return provider::resolve(&task.files, run_folder).await;
    };
    let context_file = context_file.context("a file list script needs a project")?;
    let log = run_folder.join(LIST_LOG);
    let limit = LIST_TIMEOUT_S;
    run_python(
        config,
        task,
        script,
        &log,
        Some(context_file),
        limit,
        deadline,
        cancel,
    )
    .await
    .with_context(|| format!("file list script {}", script.display()))?;
    let selected = std::fs::read_to_string(run_folder.join(context::FILES_FILE))
        .context("the file list script did not call rbp.set_files")?;
    let root = task.context.as_ref().map(|c| c.root.clone());
    let files: Vec<PathBuf> = selected
        .lines()
        .map(|line| line.trim_start_matches('\u{feff}').trim())
        .filter(|line| !line.is_empty())
        .map(|line| root.clone().unwrap_or_default().join(line))
        .collect();
    Ok(files)
}

/// Runs a script outside Revit, adding its output to `log`.
#[allow(clippy::too_many_arguments)]
async fn run_python(
    config: &RunnerConfig,
    task: &Task,
    script: &Path,
    log: &Path,
    context_file: Option<&Path>,
    limit_s: u64,
    deadline: Option<Instant>,
    cancel: &CancellationToken,
) -> Result<()> {
    let python = config.python.as_ref().context("no Python was given")?;
    let log_name = log.file_name().unwrap_or_default().to_string_lossy();
    let run_folder = log.parent().context("the log has no folder")?;
    let output = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)?;
    let errors = output.try_clone()?;
    let search_path = std::env::join_paths(&task.python_path)?;
    let mut command = CommandWrap::with_new(python, |c| {
        c.arg(script)
            .current_dir(script.parent().unwrap_or(run_folder))
            .env("IRONPYTHONPATH", &search_path)
            .env("PYTHONPATH", &search_path)
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("RBP_RUN_FOLDER", run_folder)
            .stdin(Stdio::null())
            .stdout(output)
            .stderr(errors);
        if let Some(file) = context_file {
            c.env("RBP_CONTEXT", file);
        }
    });
    kill_as_a_tree(&mut command);
    let mut child = command
        .spawn()
        .with_context(|| format!("cannot start {}", python.display()))?;

    let limit = Instant::now() + Duration::from_secs(limit_s);
    let limit = deadline.map_or(limit, |d| d.min(limit));
    let status = tokio::select! {
        status = child.wait() => Some(status?),
        _ = cancel.cancelled() => None,
        _ = tokio::time::sleep_until(limit) => None,
    };
    match status {
        Some(status) => {
            anyhow::ensure!(status.success(), "failed with {status}; see {log_name}");
            Ok(())
        }
        None => {
            child.start_kill()?;
            child.wait().await?;
            anyhow::bail!("stopped before it finished")
        }
    }
}

fn kill_as_a_tree(command: &mut CommandWrap) {
    command.wrap(KillOnDrop);
    #[cfg(windows)]
    command.wrap(process_wrap::tokio::JobObject);
    #[cfg(unix)]
    command.wrap(process_wrap::tokio::ProcessGroup::leader());
}

#[allow(clippy::too_many_arguments)]
async fn run_file(
    config: &RunnerConfig,
    task: &Task,
    model: &Path,
    folder: &Path,
    context_file: Option<&Path>,
    deadline: Option<Instant>,
    cancel: &CancellationToken,
    on_activity: &mut (dyn FnMut(&Activity) + Send),
) -> Result<Attempt> {
    let log_folder = folder.join("logs");
    std::fs::create_dir_all(&log_folder)?;
    let file_list = folder.join("files.txt");
    let job_file = folder.join("job.json");
    let events_file = folder.join("events.jsonl");
    std::fs::write(&file_list, format!("{}\n", model.display()))?;
    std::fs::write(
        &job_file,
        serde_json::to_vec_pretty(&json!({
            "events_path": events_file,
            "scripts": task.scripts,
            "python_path": task.python_path,
            "context_path": context_file,
            "session": task.live,
        }))?,
    )?;

    let stdout = std::fs::File::create(folder.join("stdout.log"))?;
    let stderr = std::fs::File::create(folder.join("stderr.log"))?;
    let mut command = CommandWrap::with_new(&config.batchrvt, |c| {
        c.arg("--file_list")
            .arg(&file_list)
            .arg("--task_script")
            .arg(&config.wrapper_script)
            .arg("--task_data")
            .arg(&job_file)
            .arg("--log_folder")
            .arg(&log_folder)
            .arg("--worksets")
            .arg(task.open.worksets.as_option())
            .arg(match task.open.mode {
                OpenMode::Detach => "--detach",
                OpenMode::CreateNewLocal => "--create_new_local",
            })
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(stderr);
        if task.open.audit {
            c.arg("--audit");
        }
        if let Some(version) = task.revit_version {
            c.arg("--revit_version").arg(version.to_string());
        }
        match &config.revit_arguments {
            Some(arguments) => c.env(REVIT_ARGUMENTS_VARIABLE, arguments),
            None => c.env_remove(REVIT_ARGUMENTS_VARIABLE),
        };
    });
    // Revit is a child of BatchRvt.exe, so both must be killed together.
    kill_as_a_tree(&mut command);

    let mut child = command
        .spawn()
        .with_context(|| format!("cannot start {}", config.batchrvt.display()))?;
    let files = Watched {
        events: events_file,
        console: Tail::new(folder.join("stdout.log")),
    };
    monitor(&mut *child, task, files, deadline, cancel, on_activity).await
}

/// What `monitor` reads while a file is processed.
struct Watched {
    events: PathBuf,
    console: Tail,
}

/// Waits for the process tree to end, enforcing the time limits.
///
/// The startup limit matters: BatchRvt restarts Revit without limit if Revit exits
/// before it begins on a file.
async fn monitor(
    child: &mut dyn ChildWrapper,
    task: &Task,
    mut files: Watched,
    deadline: Option<Instant>,
    cancel: &CancellationToken,
    on_activity: &mut (dyn FnMut(&Activity) + Send),
) -> Result<Attempt> {
    let mut activity = Activity::default();
    // Events already handled, as the whole file is read each time.
    let mut seen = 0;
    let seconds = Duration::from_secs;
    let mut limit = Instant::now() + seconds(task.timeouts.startup_s);
    let mut started = false;
    let mut outcome: Option<Attempt> = None;
    let mut batchrvt_gone: Option<Instant> = None;
    let mut revit_checked: Option<Instant> = None;
    let mut revit_pid = None;
    // The session ends itself when idle; this is in case it cannot.
    let idle_limit = seconds(task.live.as_ref().map_or(0, |l| l.idle_s) + 60);
    let request_limit = seconds(task.live.as_ref().map_or(0, |l| l.request_s));
    let mut request = None;

    loop {
        // Check for exit before reading, so the last events cannot be missed.
        let mut exited = child.try_wait()?.is_some();
        // On Windows the above waits for every process BatchRvt started, and helpers
        // started by Revit can outlive it by a long time.
        if !exited && child.inner_mut().try_wait()?.is_some() {
            let since = *batchrvt_gone.get_or_insert_with(Instant::now);
            let check_due = since.elapsed() >= LEFTOVER_SETTLE
                && revit_checked.is_none_or(|at| at.elapsed() >= REVIT_CHECK_INTERVAL);
            let revit_running = if check_due {
                revit_checked = Some(Instant::now());
                // Only this Revit matters, if it is known; others may be at work.
                match revit_pid {
                    Some(pid) => host::revit_is_running(pid).await.map(usize::from),
                    None => host::count_revit_processes().await,
                }
            } else {
                None
            };
            if stop_leftovers(since.elapsed(), revit_running) {
                child.start_kill()?;
                child.wait().await?;
                exited = true;
            }
        }

        let before = activity.clone();
        let events = read_events(&files.events)?;
        let new = events.len().saturating_sub(seen);
        seen = events.len();
        for event in events.into_iter().skip(seen - new) {
            match event {
                Event::Started { pid } if !started => {
                    revit_pid = pid;
                    started = true;
                    limit = Instant::now() + seconds(task.timeouts.per_file_s);
                }
                Event::Script {
                    name,
                    number,
                    count,
                } => {
                    activity = Activity {
                        script: Some(ScriptPosition {
                            name,
                            number,
                            count,
                        }),
                        progress: None,
                        session: None,
                    };
                }
                Event::Ready => {
                    activity.session = Some(SessionActivity::default());
                    limit = Instant::now() + idle_limit;
                }
                Event::Request { number } => {
                    let session = activity.session.get_or_insert_default();
                    session.requests.push(RequestOutcome {
                        number,
                        ok: None,
                        message: None,
                    });
                    request = Some(number);
                    limit = Instant::now() + request_limit;
                }
                Event::RequestDone {
                    number,
                    ok,
                    message,
                } => {
                    let session = activity.session.get_or_insert_default();
                    if let Some(done) = session.requests.iter_mut().find(|r| r.number == number) {
                        done.ok = Some(ok);
                        done.message = (!message.is_empty()).then_some(message);
                    }
                    request = None;
                    limit = Instant::now() + idle_limit;
                }
                Event::Finished { status, message } if outcome.is_none() => {
                    let state = match status {
                        Status::Ok => FileState::Succeeded,
                        Status::Error => FileState::ScriptError,
                    };
                    outcome = Some(Attempt::new(state, message));
                    limit = Instant::now() + seconds(task.timeouts.exit_grace_s);
                }
                _ => {}
            }
        }

        // Before the first script, lines of this shape are RBP's own output.
        if let Some(progress) = files.console.latest() {
            if started {
                activity.progress = Some(progress);
            }
        }
        if activity != before {
            on_activity(&activity);
        }

        if exited {
            return Ok(outcome.unwrap_or_else(|| {
                if started {
                    Attempt::new(
                        FileState::RevitCrashed,
                        "the process ended while a script was running".to_string(),
                    )
                } else {
                    Attempt::new(
                        FileState::NotStarted,
                        "the process ended before any script started; see the logs".to_string(),
                    )
                }
            }));
        }

        let now = Instant::now();
        let stop = if cancel.is_cancelled() {
            Some(Attempt::new(FileState::Cancelled, None))
        } else if deadline.is_some_and(|d| now >= d) {
            Some(Attempt::new(
                FileState::TimedOut,
                "the task time limit was reached".to_string(),
            ))
        } else if now >= limit {
            let message = if let Some(number) = request {
                format!(
                    "request {number} did not finish within {}s",
                    request_limit.as_secs()
                )
            } else if started {
                format!(
                    "scripts did not finish within {}s",
                    task.timeouts.per_file_s
                )
            } else {
                format!("no script started within {}s", task.timeouts.startup_s)
            };
            Some(Attempt::new(FileState::TimedOut, message))
        } else {
            None
        };
        if let Some(stop) = stop {
            child.start_kill()?;
            child.wait().await?;
            // Scripts which had already finished keep their result.
            return Ok(outcome.unwrap_or(stop));
        }

        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether to stop what BatchRvt left behind, `since` it exited. `revit_running` counts
/// its Revit if that is known, else every Revit on the machine; `None` if that was not looked
/// up or cannot be told.
fn stop_leftovers(since: Duration, revit_running: Option<usize>) -> bool {
    since >= LEFTOVER_GRACE || (since >= LEFTOVER_SETTLE && revit_running == Some(0))
}

/// Every complete line so far. A line still being written is left for the next poll.
fn read_events(path: &Path) -> Result<Vec<Event>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        // Windows can refuse a read while the writer has the file open.
        Err(_) => return Ok(Vec::new()),
    };
    let complete = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    Ok(String::from_utf8_lossy(&bytes[..complete])
        .lines()
        .filter_map(|line| serde_json::from_str(line.trim_start_matches('\u{feff}')).ok())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftovers_get_the_full_wait_only_while_revit_runs() {
        let after = |s, revit| stop_leftovers(Duration::from_secs(s), revit);
        assert!(!after(4, Some(0)));
        assert!(after(5, Some(0)));
        assert!(!after(59, Some(1)));
        assert!(!after(59, None));
        assert!(after(60, Some(1)));
        assert!(after(60, None));
    }
}
