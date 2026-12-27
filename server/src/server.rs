//! HTTP API, queue and front end. Runs are processed one at a time, oldest first.
//!
//! Each run is a folder: `submitted.json` holds the task, `work/` is the runner's folder.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::extract::{ConnectInfo, Path as UrlPath, Query, Request, State};
use axum::http::{header, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::host;
use crate::network;
use crate::project::Catalogue;
use crate::report::{FileReport, FileState, Report, RunState};
use crate::runner::{self, RunnerConfig};
use crate::task::{ChainStep, FileSource, RunContext, Task};

mod flows;
mod session;

pub use session::{History, Request as SessionRequest, RequestState, SessionView};

// The front end, built from `src-js/` by `npm run build` and committed.
const PAGE: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const APP_CSS: &str = include_str!("../web/app.css");
const RECENT_RUNS: usize = 20;
/// The most console output returned by one request.
const CONSOLE_CHUNK: u64 = 64 * 1024;

pub struct Settings {
    pub runner: RunnerConfig,
    pub data_folder: PathBuf,
    /// Only scripts inside these folders may be run.
    pub script_roots: Vec<PathBuf>,
    /// Allows `files.command`, which runs any program the caller names.
    pub allow_commands: bool,
    pub token: String,
    /// Projects and task templates which can be run by name.
    pub catalogue: Option<Catalogue>,
    /// Lets any machine on the local network watch without the token. Starting and
    /// cancelling still need it.
    pub open_view: bool,
    /// Names, besides the machine's own, by which a browser may reach the server.
    pub hosts: Vec<String>,
}

#[derive(Serialize)]
struct ProjectView {
    name: String,
    error: Option<String>,
    revit_version: Option<u16>,
    root: Option<PathBuf>,
    tasks: Vec<TaskView>,
    chains: Vec<ChainView>,
}

#[derive(Serialize)]
struct ChainView {
    name: String,
    error: Option<String>,
    /// The names of its steps.
    tasks: Vec<String>,
}

#[derive(Serialize)]
struct TaskView {
    name: String,
    error: Option<String>,
    files: Option<String>,
    scripts: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunView {
    pub id: String,
    #[serde(flatten)]
    pub report: Report,
    /// Set if the run is a live session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionView>,
}

impl RunView {
    fn of(id: &str, entry: &Entry) -> Self {
        Self {
            id: id.to_string(),
            report: entry.report.clone(),
            session: session::view(entry),
        }
    }
}

struct Entry {
    task: Task,
    report: Report,
    cancel: CancellationToken,
    /// Empty unless the run is a live session.
    history: History,
}

pub struct Server {
    settings: Settings,
    /// Ids sort in the order the runs were submitted.
    runs: Mutex<BTreeMap<String, Entry>>,
    wake: Notify,
    /// Held while a session is started, so that there is only one.
    starting: Mutex<()>,
    shutdown: CancellationToken,
}

impl Server {
    /// Loads earlier runs. Those still queued stay queued; one which was running is marked
    /// interrupted, because repeating it could apply a change to a model twice.
    pub fn open(mut settings: Settings) -> Result<Arc<Self>> {
        for root in &mut settings.script_roots {
            *root = root
                .canonicalize()
                .with_context(|| format!("scripts folder not found: {}", root.display()))?;
        }
        // The library's scripts can be run; it is where the tasks take them from.
        if let Some(catalogue) = &mut settings.catalogue {
            catalogue.library = std::path::absolute(&catalogue.library)?;
            let library = catalogue
                .library
                .canonicalize()
                .with_context(|| format!("library not found: {}", catalogue.library.display()))?;
            settings.script_roots.push(library);
        }
        let runs_folder = settings.data_folder.join("runs");
        std::fs::create_dir_all(&runs_folder)?;
        let mut runs = BTreeMap::new();
        for folder in std::fs::read_dir(&runs_folder)? {
            let folder = folder?;
            let id = folder.file_name().to_string_lossy().into_owned();
            let Ok(task) = read_json::<Task>(&folder.path().join("submitted.json")) else {
                continue;
            };
            let work = folder.path().join("work");
            let report = match read_json::<Report>(&work.join("report.json")) {
                Ok(mut report) => {
                    if matches!(report.state, RunState::Running | RunState::Queued) {
                        interrupt(&mut report);
                        report.save(&work)?;
                    }
                    report
                }
                // A work folder without a report was abandoned as it started.
                Err(_) if work.exists() => {
                    let mut report = queued_report(&task);
                    report.state = RunState::Interrupted;
                    report
                }
                Err(_) => queued_report(&task),
            };
            let entry = Entry {
                history: session::load_history(&folder.path()),
                task,
                report,
                cancel: CancellationToken::new(),
            };
            runs.insert(id, entry);
        }
        Ok(Arc::new(Self {
            settings,
            runs: Mutex::new(runs),
            wake: Notify::new(),
            starting: Mutex::new(()),
            shutdown: CancellationToken::new(),
        }))
    }

    /// Stops the current run and the worker. Queued runs are kept for next time.
    pub fn shut_down(&self) {
        self.shutdown.cancel();
    }

    /// Processes the queue until [`Server::shut_down`].
    pub async fn work(self: Arc<Self>) {
        while !self.shutdown.is_cancelled() {
            self.skip_broken_chains();
            let next = self
                .runs
                .lock()
                .unwrap()
                .iter_mut()
                .find(|(_, e)| e.report.state == RunState::Queued)
                .map(|(id, entry)| {
                    entry.report.state = RunState::Running;
                    entry.cancel = self.shutdown.child_token();
                    (id.clone(), entry.task.clone(), entry.cancel.clone())
                });
            match next {
                Some((id, task, cancel)) => self.run_one(&id, &task, &cancel).await,
                None => tokio::select! {
                    _ = self.wake.notified() => {}
                    _ = self.shutdown.cancelled() => {}
                },
            }
        }
    }

    /// Marks the queued steps whose chain cannot carry on. Ids are in step order, so a
    /// step is skipped before the one after it is looked at.
    fn skip_broken_chains(&self) {
        let mut runs = self.runs.lock().unwrap();
        let ids: Vec<String> = runs.keys().cloned().collect();
        for id in ids {
            let entry = &runs[&id];
            let Some(step) = entry.report.chain.clone() else {
                continue;
            };
            let broken = entry.report.state == RunState::Queued
                && runs.values().any(|e| {
                    e.report
                        .chain
                        .as_ref()
                        .is_some_and(|c| c.id == step.id && c.step < step.step)
                        && !matches!(
                            e.report.state,
                            RunState::Succeeded
                                | RunState::NothingToDo
                                | RunState::Queued
                                | RunState::Running
                        )
                });
            if !broken {
                continue;
            }
            let Some(entry) = runs.get_mut(&id) else {
                continue;
            };
            entry.report.state = RunState::Skipped;
            entry.report.message = Some("an earlier step of the chain did not succeed".into());
            for file in &mut entry.report.files {
                file.state = FileState::Skipped;
            }
            let work = self.run_folder(&id).join("work");
            let saved = std::fs::create_dir_all(&work).and_then(|()| entry.report.save(&work));
            if let Err(error) = saved {
                eprintln!("cannot save the report of run {id}: {error}");
            }
        }
    }

    /// Where `rbp.output_of` finds each task of the project: the folder of its last
    /// successful run. A step of this chain which had nothing to do has no output, and an
    /// older one must not stand in for it.
    fn outputs(&self, context: &RunContext) -> BTreeMap<String, PathBuf> {
        let chain = context.chain.as_ref().map(|c| c.id.as_str());
        let mut outputs = BTreeMap::new();
        for entry in self.runs.lock().unwrap().values() {
            let Some(other) = entry.task.context.as_ref() else {
                continue;
            };
            if other.project != context.project {
                continue;
            }
            match (entry.report.state, &entry.report.output_folder) {
                (RunState::Succeeded, Some(folder)) => {
                    outputs.insert(other.task.clone(), folder.clone());
                }
                (RunState::NothingToDo, _)
                    if chain.is_some() && other.chain.as_ref().map(|c| c.id.as_str()) == chain =>
                {
                    outputs.remove(&other.task);
                }
                _ => {}
            }
        }
        outputs
    }

    async fn run_one(&self, id: &str, task: &Task, cancel: &CancellationToken) {
        let mut task = task.clone();
        if let Some(context) = &mut task.context {
            context.outputs = self.outputs(context);
        }
        let task = &task;
        let work = self.run_folder(id).join("work");
        // The allowed folders may have changed since the task was queued.
        let result = match self.check(task) {
            Ok(()) => {
                let update = |report: &Report| self.store(id, report.clone());
                runner::run_observed(&self.settings.runner, task, &work, cancel, &update).await
            }
            Err(message) => Err(anyhow::anyhow!(message)),
        };
        let mut report = match result {
            Ok(report) => report,
            Err(error) => {
                let mut report = queued_report(task);
                report.state = RunState::Error;
                report.message = Some(format!("{error:#}"));
                report
            }
        };
        if self.shutdown.is_cancelled() {
            interrupt(&mut report);
        }
        let _ = std::fs::create_dir_all(&work);
        if let Err(error) = report.save(&work) {
            eprintln!("cannot save the report of run {id}: {error}");
        }
        self.store(id, report);
    }

    fn store(&self, id: &str, report: Report) {
        let folder = self.run_folder(id);
        if let Some(entry) = self.runs.lock().unwrap().get_mut(id) {
            entry.report = report;
            session::follow(entry, &folder);
        }
    }

    fn run_folder(&self, id: &str) -> PathBuf {
        self.settings.data_folder.join("runs").join(id)
    }

    /// Whether this server is willing to run the task.
    fn check(&self, task: &Task) -> Result<(), String> {
        task.validate().map_err(|e| format!("{e:#}"))?;
        let list_script = match &task.files {
            FileSource::Script(script) => Some(script),
            _ => None,
        };
        let used = task.scripts.iter().chain(&task.after).chain(list_script);
        let own = self.own_paths(task.live.is_some());
        for path in used.clone().chain(&task.python_path) {
            if path.is_relative() {
                return Err(format!("paths must be absolute: {}", path.display()));
            }
        }
        if self.settings.runner.python.is_none() {
            if !task.after.is_empty() {
                return Err("`after` scripts are off; start the server with --python".into());
            }
            if list_script.is_some() {
                return Err("file list scripts are off; start the server with --python".into());
            }
        }
        // Shared libraries named in the server's settings may be imported from anywhere.
        let libraries: Vec<PathBuf> = self
            .settings
            .catalogue
            .iter()
            .flat_map(|c| c.libraries.values().flatten())
            .filter_map(|p| p.canonicalize().ok())
            .collect();
        let inside = |path: &Path, also: &[PathBuf]| -> Result<(), String> {
            let real = path
                .canonicalize()
                .map_err(|e| format!("{}: {e}", path.display()))?;
            let mut roots = self.settings.script_roots.iter().chain(also);
            if roots.any(|r| real.starts_with(r)) {
                Ok(())
            } else {
                Err(format!("outside the allowed folders: {}", path.display()))
            }
        };
        for script in used {
            inside(script, &own)?;
        }
        let allowed: Vec<PathBuf> = libraries.into_iter().chain(own.clone()).collect();
        for folder in &task.python_path {
            inside(folder, &allowed)?;
        }
        let relative: Option<&Path> = match &task.files {
            FileSource::List(files) => files.iter().find(|f| f.is_relative()).map(|f| f.as_path()),
            FileSource::Folder { path, .. } => path.is_relative().then_some(path.as_path()),
            FileSource::Command { .. } if !self.settings.allow_commands => {
                return Err("files.command is off; start the server with --allow-commands".into())
            }
            FileSource::Command { .. } | FileSource::Script(_) | FileSource::Gathered(_) => None,
        };
        match relative {
            Some(path) => Err(format!("paths must be absolute: {}", path.display())),
            None => Ok(()),
        }
    }

    fn catalogue(&self) -> Result<&Catalogue, (StatusCode, String)> {
        self.settings.catalogue.as_ref().ok_or((
            StatusCode::NOT_FOUND,
            "the server has no projects".to_string(),
        ))
    }

    /// Every project and its tasks, as the files are now. Mistakes are listed, not hidden.
    fn projects(&self) -> Result<Vec<ProjectView>, (StatusCode, String)> {
        let catalogue = self.catalogue()?;
        let names = catalogue
            .project_names()
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")))?;
        let view = |name: String| match catalogue.project(&name) {
            Err(error) => ProjectView {
                error: Some(format!("{error:#}")),
                name,
                revit_version: None,
                root: None,
                tasks: Vec::new(),
                chains: Vec::new(),
            },
            Ok(project) => ProjectView {
                error: None,
                revit_version: Some(project.revit_version),
                root: Some(project.root),
                tasks: project
                    .tasks
                    .iter()
                    .map(|task| self.task_view(catalogue, &name, task))
                    .collect(),
                chains: project
                    .chains
                    .iter()
                    .map(|chain| self.chain_view(catalogue, &name, chain))
                    .collect(),
                name,
            },
        };
        Ok(names.into_iter().map(view).collect())
    }

    fn chain_view(&self, catalogue: &Catalogue, project: &str, name: &str) -> ChainView {
        let checked = catalogue
            .compose_chain(project, name, &[])
            .map_err(|e| format!("{e:#}"))
            .and_then(|steps| steps.iter().try_for_each(|task| self.check(task)));
        ChainView {
            name: name.to_string(),
            error: checked.err(),
            tasks: catalogue.chain(name).map(|c| c.tasks).unwrap_or_default(),
        }
    }

    fn run_chain(
        &self,
        project: &str,
        chain: &str,
        skip: &[String],
    ) -> Result<Vec<String>, (StatusCode, String)> {
        let steps = self
            .catalogue()?
            .compose_chain(project, chain, skip)
            .map_err(|e| (StatusCode::BAD_REQUEST, format!("{e:#}")))?;
        self.submit_all(steps, Some(chain))
    }

    fn task_view(&self, catalogue: &Catalogue, project: &str, name: &str) -> TaskView {
        let composed = catalogue
            .compose(project, name)
            .map_err(|e| format!("{e:#}"))
            .and_then(|task| self.check(&task).map(|()| task));
        let file_name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into();
        match composed {
            Err(error) => TaskView {
                name: name.to_string(),
                error: Some(error),
                files: None,
                scripts: Vec::new(),
            },
            Ok(task) => TaskView {
                name: name.to_string(),
                error: None,
                files: Some(match &task.files {
                    FileSource::List(files) => format!("{} listed files", files.len()),
                    FileSource::Folder { path, .. } => format!("files in {}", path.display()),
                    FileSource::Script(script) => format!("chosen by {}", file_name(script)),
                    FileSource::Command { program, .. } => format!("listed by {program}"),
                    FileSource::Gathered(from) => format!("gathered by {from}"),
                }),
                scripts: task
                    .scripts
                    .iter()
                    .chain(&task.after)
                    .map(file_name)
                    .collect(),
            },
        }
    }

    fn run_task(&self, project: &str, task: &str) -> Result<String, (StatusCode, String)> {
        let task = self
            .catalogue()?
            .compose(project, task)
            .map_err(|e| (StatusCode::BAD_REQUEST, format!("{e:#}")))?;
        self.submit(task)
    }

    /// Repeats a run, or only the files of it which did not succeed.
    fn again(&self, id: &str, failed_only: bool) -> Result<String, (StatusCode, String)> {
        let task = {
            let runs = self.runs.lock().unwrap();
            let entry = runs
                .get(id)
                .ok_or((StatusCode::NOT_FOUND, "no such run".to_string()))?;
            if entry.task.live.is_some() {
                return Err((
                    StatusCode::CONFLICT,
                    "start a new session instead".to_string(),
                ));
            }
            let mut task = entry.task.clone();
            // A repeated step stands alone; it does not restart the rest of its chain.
            if let Some(context) = &mut task.context {
                context.chain = None;
            }
            if failed_only {
                let failed: Vec<PathBuf> = entry
                    .report
                    .files
                    .iter()
                    .filter(|f| f.state != FileState::Succeeded)
                    .map(|f| f.path.clone())
                    .collect();
                if failed.is_empty() {
                    return Err((StatusCode::CONFLICT, "no file failed".to_string()));
                }
                task.files = FileSource::List(failed);
            }
            task
        };
        self.submit(task)
    }

    fn submit(&self, task: Task) -> Result<String, (StatusCode, String)> {
        Ok(self.submit_all(vec![task], None)?.remove(0))
    }

    /// Queues tasks one after another, with nothing in between: the steps of a chain if it
    /// is named. All are checked before any is queued.
    fn submit_all(
        &self,
        tasks: Vec<Task>,
        chain: Option<&str>,
    ) -> Result<Vec<String>, (StatusCode, String)> {
        for task in &tasks {
            self.check(task).map_err(|e| (StatusCode::BAD_REQUEST, e))?;
        }
        let internal = |e: std::io::Error| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
        let mut runs = self.runs.lock().unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or_default();
        // Always later than the newest run, so that ids stay unique and in order.
        let newest = runs
            .keys()
            .next_back()
            .and_then(|id| id.parse::<u128>().ok());
        let first = now.max(newest.map_or(0, |n| n + 1));
        let of = tasks.len() as u32;
        let mut ids = Vec::new();
        for (number, mut task) in (0u32..).zip(tasks) {
            let id = format!("{:015}", first + u128::from(number));
            if let (Some(name), Some(context)) = (chain, &mut task.context) {
                context.chain = Some(ChainStep {
                    id: format!("{first:015}"),
                    name: name.to_string(),
                    step: number + 1,
                    of,
                });
            }
            let folder = self.run_folder(&id);
            std::fs::create_dir_all(&folder).map_err(internal)?;
            if let Some(live) = &mut task.live {
                live.requests = folder.join("requests");
            }
            let json = serde_json::to_vec_pretty(&task).map_err(|e| internal(e.into()))?;
            std::fs::write(folder.join("submitted.json"), json).map_err(internal)?;
            let entry = Entry {
                history: History::default(),
                report: queued_report(&task),
                task,
                cancel: CancellationToken::new(),
            };
            runs.insert(id.clone(), entry);
            ids.push(id);
        }
        drop(runs);
        self.wake.notify_one();
        Ok(ids)
    }

    fn cancel(&self, id: &str) -> StatusCode {
        let mut runs = self.runs.lock().unwrap();
        let Some(entry) = runs.get_mut(id) else {
            return StatusCode::NOT_FOUND;
        };
        match entry.report.state {
            RunState::Queued => {
                entry.report.state = RunState::Cancelled;
                let work = self.run_folder(id).join("work");
                if std::fs::create_dir_all(&work)
                    .and_then(|()| entry.report.save(&work))
                    .is_err()
                {
                    return StatusCode::INTERNAL_SERVER_ERROR;
                }
                StatusCode::ACCEPTED
            }
            RunState::Running => {
                entry.cancel.cancel();
                StatusCode::ACCEPTED
            }
            _ => StatusCode::CONFLICT,
        }
    }

    fn view(&self, id: &str) -> Option<RunView> {
        self.runs
            .lock()
            .unwrap()
            .get(id)
            .map(|e| RunView::of(id, e))
    }

    /// Whether a run has stopped writing. `None` if there is no such run.
    fn finished(&self, id: &str) -> Option<bool> {
        let runs = self.runs.lock().unwrap();
        Some(runs.get(id)?.report.state != RunState::Running)
    }

    /// Console output of a file's last attempt. `None` if there is no such run or file.
    fn console(&self, id: &str, file: usize, from: Option<u64>) -> Option<Console> {
        let folder = {
            let runs = self.runs.lock().unwrap();
            let run = runs.get(id)?;
            let done = run.report.state != RunState::Running;
            (run.report.files.get(file)?.log_folder.clone(), done)
        };
        let (folder, done) = folder;
        let empty = Console {
            text: String::new(),
            next: 0,
            done,
        };
        Some(folder.map_or(empty, |folder| {
            read_console(&folder.join("stdout.log"), from, done)
        }))
    }

    fn status(&self) -> Status {
        let runs = self.runs.lock().unwrap();
        let view = |(id, e): (&String, &Entry)| RunView::of(id, e);
        let in_state = |state: RunState| runs.iter().filter(move |(_, e)| e.report.state == state);
        Status {
            current: in_state(RunState::Running).next().map(view),
            queued: in_state(RunState::Queued).map(view).collect(),
            recent: runs
                .iter()
                .rev()
                .filter(|(_, e)| !matches!(e.report.state, RunState::Queued | RunState::Running))
                .take(RECENT_RUNS)
                .map(view)
                .collect(),
        }
    }
}

#[derive(Serialize)]
struct Console {
    text: String,
    /// Pass as `from` to get what has been written since.
    next: u64,
    /// Nothing more will be added.
    done: bool,
}

/// From `from`, or else the end of the log. Stops at the last complete line, so that
/// a line or a character is never returned in halves.
fn read_console(path: &Path, from: Option<u64>, done: bool) -> Console {
    let read = || -> std::io::Result<Console> {
        let mut file = std::fs::File::open(path)?;
        let length = file.metadata()?.len();
        let start = from
            .unwrap_or(length.saturating_sub(CONSOLE_CHUNK))
            .min(length);
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = Vec::new();
        file.take(CONSOLE_CHUNK).read_to_end(&mut bytes)?;
        // A very long line is returned in pieces rather than never.
        let end = match bytes.iter().rposition(|&b| b == b'\n') {
            Some(last) => last + 1,
            None if bytes.len() as u64 == CONSOLE_CHUNK => bytes.len(),
            // nothing will complete the last line of a log which was cut off
            None if done => bytes.len(),
            None => 0,
        };
        Ok(Console {
            text: String::from_utf8_lossy(&bytes[..end]).into_owned(),
            next: start + end as u64,
            done: done && start + end as u64 == length,
        })
    };
    // The log may not exist yet.
    read().unwrap_or(Console {
        text: String::new(),
        next: from.unwrap_or(0),
        done,
    })
}

#[derive(Serialize)]
struct Status {
    current: Option<RunView>,
    queued: Vec<RunView>,
    recent: Vec<RunView>,
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    Ok(serde_json::from_slice(&std::fs::read(path)?)?)
}

fn queued_report(task: &Task) -> Report {
    let files = match &task.files {
        FileSource::List(files) => files.iter().cloned().map(FileReport::pending).collect(),
        _ => Vec::new(),
    };
    Report {
        task: task.name.clone(),
        state: RunState::Queued,
        message: None,
        files,
        output_folder: None,
        library_commit: None,
        chain: task.context.as_ref().and_then(|c| c.chain.clone()),
    }
}

fn interrupt(report: &mut Report) {
    report.state = RunState::Interrupted;
    for file in &mut report.files {
        match file.state {
            FileState::Running | FileState::Cancelled => file.state = FileState::Interrupted,
            FileState::Pending => file.state = FileState::Skipped,
            _ => {}
        }
        file.activity = None;
    }
}

/// The front end is public, as it holds no data. Everything under `/api` needs the token.
pub fn router(server: Arc<Server>) -> Router {
    let api = Router::new()
        .route("/projects", get(projects))
        .route("/projects/{project}/tasks/{task}/run", post(run_task))
        .route("/projects/{project}/chains/{chain}/run", post(run_chain))
        .route("/runs/{id}/again", post(again))
        .route("/runs/{id}/list/console", get(list_console))
        .route("/status", get(status))
        .route("/host", get(host))
        .route("/tasks", post(submit))
        .route("/runs/{id}", get(run))
        .route("/runs/{id}/cancel", post(cancel))
        .route("/runs/{id}/files/{file}/console", get(console))
        .route("/runs/{id}/after/console", get(after_console))
        .merge(session::routes())
        .merge(flows::routes())
        .route_layer(middleware::from_fn_with_state(server.clone(), authorise));
    Router::new()
        .route("/", get(page))
        .route("/flows", get(page))
        .route("/app.js", get(app_js))
        .route("/app.css", get(app_css))
        .nest("/api", api)
        .layer(middleware::from_fn_with_state(server.clone(), local_only))
        .with_state(server)
}

/// Turns away anything from outside the local network. With open viewing it also checks the
/// name the server was reached by, so that a web site cannot read it through a visitor's
/// browser by pointing its own name here.
async fn local_only(State(server): State<Arc<Server>>, request: Request, next: Next) -> Response {
    let peer = request.extensions().get::<ConnectInfo<SocketAddr>>();
    if peer.is_some_and(|ConnectInfo(address)| !network::is_local(address.ip())) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if server.settings.open_view {
        let host = request
            .headers()
            .get(header::HOST)
            .and_then(|v| v.to_str().ok());
        if host.is_some_and(|host| !network::is_own_name(host, &server.settings.hosts)) {
            return (StatusCode::FORBIDDEN, "unknown host name").into_response();
        }
    }
    next.run(request).await
}

async fn authorise(State(server): State<Arc<Server>>, request: Request, next: Next) -> Response {
    // Sent scripts are code for this machine, so even reading them takes the token.
    let public = server.settings.open_view && !request.uri().path().contains("/scripts");
    if public && matches!(*request.method(), Method::GET | Method::HEAD) {
        return next.run(request).await;
    }
    let given = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if given == Some(server.settings.token.as_str()) {
        next.run(request).await
    } else {
        StatusCode::UNAUTHORIZED.into_response()
    }
}

async fn page() -> impl IntoResponse {
    // nothing inline and nothing from elsewhere
    let policy = "default-src 'self'";
    ([(header::CONTENT_SECURITY_POLICY, policy)], Html(PAGE))
}

async fn app_js() -> impl IntoResponse {
    let kind = "text/javascript; charset=utf-8";
    ([(header::CONTENT_TYPE, kind)], APP_JS)
}

async fn app_css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], APP_CSS)
}

async fn status(State(server): State<Arc<Server>>) -> Response {
    Json(server.status()).into_response()
}

/// What a remote client cannot otherwise see of this machine.
#[derive(Serialize)]
struct Host {
    /// `null` if it cannot be told.
    revit_processes: Option<usize>,
}

async fn host() -> Json<Host> {
    Json(Host {
        revit_processes: host::count_revit_processes().await,
    })
}

async fn submit(State(server): State<Arc<Server>>, Json(task): Json<Task>) -> Response {
    // Only the server says which project a run is for, as that decides where it writes.
    if task.context.is_some() || task.live.is_some() {
        return (
            StatusCode::BAD_REQUEST,
            "`context` and `live` cannot be sent",
        )
            .into_response();
    }
    created(server.submit(task))
}

async fn run(State(server): State<Arc<Server>>, UrlPath(id): UrlPath<String>) -> Response {
    match server.view(&id) {
        Some(view) => Json(view).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
struct ConsoleQuery {
    from: Option<u64>,
}

/// `file` counts from 0, as in the run's `files`.
async fn console(
    State(server): State<Arc<Server>>,
    UrlPath((id, file)): UrlPath<(String, usize)>,
    Query(query): Query<ConsoleQuery>,
) -> Response {
    match server.console(&id, file, query.from) {
        Some(console) => Json(console).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Output of the `after` scripts.
async fn after_console(
    State(server): State<Arc<Server>>,
    UrlPath(id): UrlPath<String>,
    Query(query): Query<ConsoleQuery>,
) -> Response {
    let Some(done) = server.finished(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let log = server.run_folder(&id).join("work").join(runner::AFTER_LOG);
    Json(read_console(&log, query.from, done)).into_response()
}

/// Output of a file list script.
async fn list_console(
    State(server): State<Arc<Server>>,
    UrlPath(id): UrlPath<String>,
    Query(query): Query<ConsoleQuery>,
) -> Response {
    let Some(done) = server.finished(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let log = server.run_folder(&id).join("work").join(runner::LIST_LOG);
    Json(read_console(&log, query.from, done)).into_response()
}

async fn projects(State(server): State<Arc<Server>>) -> Response {
    match server.projects() {
        Ok(projects) => Json(projects).into_response(),
        Err(error) => error.into_response(),
    }
}

fn created(result: Result<String, (StatusCode, String)>) -> Response {
    match result {
        Ok(id) => (StatusCode::CREATED, Json(serde_json::json!({ "id": id }))).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn run_task(
    State(server): State<Arc<Server>>,
    UrlPath((project, task)): UrlPath<(String, String)>,
) -> Response {
    created(server.run_task(&project, &task))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChainRequest {
    /// Steps to leave out.
    #[serde(default)]
    skip: Vec<String>,
}

async fn run_chain(
    State(server): State<Arc<Server>>,
    UrlPath((project, chain)): UrlPath<(String, String)>,
    Json(request): Json<ChainRequest>,
) -> Response {
    match server.run_chain(&project, &chain, &request.skip) {
        Ok(ids) => (
            StatusCode::CREATED,
            Json(serde_json::json!({ "id": ids[0], "ids": ids })),
        )
            .into_response(),
        Err(error) => error.into_response(),
    }
}

#[derive(Deserialize)]
struct Again {
    #[serde(default)]
    failed_only: bool,
}

async fn again(
    State(server): State<Arc<Server>>,
    UrlPath(id): UrlPath<String>,
    Json(again): Json<Again>,
) -> Response {
    created(server.again(&id, again.failed_only))
}

async fn cancel(State(server): State<Arc<Server>>, UrlPath(id): UrlPath<String>) -> StatusCode {
    server.cancel(&id)
}

#[cfg(test)]
mod console_tests {
    use super::read_console;

    #[test]
    fn the_cut_off_last_line_is_returned_once_nothing_will_complete_it() {
        let folder = tempfile::tempdir().unwrap();
        let log = folder.path().join("stdout.log");
        std::fs::write(&log, "one\ntw").unwrap();

        let running = read_console(&log, Some(0), false);
        assert_eq!((running.text.as_str(), running.done), ("one\n", false));

        let finished = read_console(&log, Some(running.next), true);
        assert_eq!((finished.text.as_str(), finished.done), ("tw", true));
    }
}
