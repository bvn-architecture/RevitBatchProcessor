//! HTTP API, queue and front end. Runs are processed one at a time, oldest first.
//!
//! Each run is a folder: `submitted.json` holds the task, `work/` is the runner's folder.

use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::extract::{Path as UrlPath, Query, Request, State};
use axum::http::{header, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::report::{FileReport, FileState, Report, RunState};
use crate::runner::{self, RunnerConfig};
use crate::task::{FileSource, Task};

const PAGE: &str = include_str!("../web/index.html");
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
}

#[derive(Debug, Clone, Serialize)]
pub struct RunView {
    pub id: String,
    #[serde(flatten)]
    pub report: Report,
}

struct Entry {
    task: Task,
    report: Report,
    cancel: CancellationToken,
}

pub struct Server {
    settings: Settings,
    /// Ids sort in the order the runs were submitted.
    runs: Mutex<BTreeMap<String, Entry>>,
    wake: Notify,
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

    async fn run_one(&self, id: &str, task: &Task, cancel: &CancellationToken) {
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
        if let Some(entry) = self.runs.lock().unwrap().get_mut(id) {
            entry.report = report;
        }
    }

    fn run_folder(&self, id: &str) -> PathBuf {
        self.settings.data_folder.join("runs").join(id)
    }

    /// Whether this server is willing to run the task.
    fn check(&self, task: &Task) -> Result<(), String> {
        task.validate().map_err(|e| format!("{e:#}"))?;
        let used = task.scripts.iter().chain(&task.after);
        for path in used.clone().chain(&task.python_path) {
            if path.is_relative() {
                return Err(format!("paths must be absolute: {}", path.display()));
            }
        }
        if !task.after.is_empty() && self.settings.runner.python.is_none() {
            return Err("`after` scripts are off; start the server with --python".into());
        }
        for script in used.chain(&task.python_path) {
            let real = script
                .canonicalize()
                .map_err(|e| format!("{}: {e}", script.display()))?;
            if !self
                .settings
                .script_roots
                .iter()
                .any(|r| real.starts_with(r))
            {
                return Err(format!("outside the allowed folders: {}", script.display()));
            }
        }
        let relative: Option<&Path> = match &task.files {
            FileSource::List(files) => files.iter().find(|f| f.is_relative()).map(|f| f.as_path()),
            FileSource::Folder { path, .. } => path.is_relative().then_some(path.as_path()),
            FileSource::Command { .. } if !self.settings.allow_commands => {
                return Err("files.command is off; start the server with --allow-commands".into())
            }
            FileSource::Command { .. } => None,
        };
        match relative {
            Some(path) => Err(format!("paths must be absolute: {}", path.display())),
            None => Ok(()),
        }
    }

    fn submit(&self, task: Task) -> Result<String, (StatusCode, String)> {
        self.check(&task)
            .map_err(|e| (StatusCode::BAD_REQUEST, e))?;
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
        let id = format!("{:015}", now.max(newest.map_or(0, |n| n + 1)));
        let folder = self.run_folder(&id);
        std::fs::create_dir_all(&folder).map_err(internal)?;
        let json = serde_json::to_vec_pretty(&task).map_err(|e| internal(e.into()))?;
        std::fs::write(folder.join("submitted.json"), json).map_err(internal)?;
        let entry = Entry {
            report: queued_report(&task),
            task,
            cancel: CancellationToken::new(),
        };
        runs.insert(id.clone(), entry);
        drop(runs);
        self.wake.notify_one();
        Ok(id)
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
        self.runs.lock().unwrap().get(id).map(|e| RunView {
            id: id.to_string(),
            report: e.report.clone(),
        })
    }

    /// Console output of a file's last attempt. `None` if there is no such run or file.
    fn console(&self, id: &str, file: usize, from: Option<u64>) -> Option<Console> {
        let folder = {
            let runs = self.runs.lock().unwrap();
            runs.get(id)?.report.files.get(file)?.log_folder.clone()
        };
        let empty = Console {
            text: String::new(),
            next: 0,
        };
        Some(folder.map_or(empty, |folder| {
            read_console(&folder.join("stdout.log"), from)
        }))
    }

    fn status(&self) -> Status {
        let runs = self.runs.lock().unwrap();
        let view = |(id, e): (&String, &Entry)| RunView {
            id: id.clone(),
            report: e.report.clone(),
        };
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
}

/// From `from`, or else the end of the log. Stops at the last complete line, so that
/// a line or a character is never returned in halves.
fn read_console(path: &Path, from: Option<u64>) -> Console {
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
            None => 0,
        };
        Ok(Console {
            text: String::from_utf8_lossy(&bytes[..end]).into_owned(),
            next: start + end as u64,
        })
    };
    // The log may not exist yet.
    read().unwrap_or(Console {
        text: String::new(),
        next: from.unwrap_or(0),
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
        .route("/status", get(status))
        .route("/host", get(host))
        .route("/tasks", post(submit))
        .route("/runs/{id}", get(run))
        .route("/runs/{id}/cancel", post(cancel))
        .route("/runs/{id}/files/{file}/console", get(console))
        .route("/runs/{id}/after/console", get(after_console))
        .route_layer(middleware::from_fn_with_state(server.clone(), authorise));
    Router::new()
        .route("/", get(page))
        .nest("/api", api)
        .with_state(server)
}

async fn authorise(State(server): State<Arc<Server>>, request: Request, next: Next) -> Response {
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
    let policy = "default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'";
    ([(header::CONTENT_SECURITY_POLICY, policy)], Html(PAGE))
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
        revit_processes: count_revit_processes().await,
    })
}

#[cfg(windows)]
async fn count_revit_processes() -> Option<usize> {
    let output = tokio::process::Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq Revit.exe", "/FO", "CSV", "/NH"])
        .output()
        .await
        .ok()?;
    let listed = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| line.starts_with("\"Revit.exe\""))
        .count();
    output.status.success().then_some(listed)
}

#[cfg(not(windows))]
async fn count_revit_processes() -> Option<usize> {
    None
}

async fn submit(State(server): State<Arc<Server>>, Json(task): Json<Task>) -> Response {
    match server.submit(task) {
        Ok(id) => (StatusCode::CREATED, Json(serde_json::json!({ "id": id }))).into_response(),
        Err(error) => error.into_response(),
    }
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
    if server.view(&id).is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let log = server.run_folder(&id).join("work").join(runner::AFTER_LOG);
    Json(read_console(&log, query.from)).into_response()
}

async fn cancel(State(server): State<Arc<Server>>, UrlPath(id): UrlPath<String>) -> StatusCode {
    server.cancel(&id)
}
