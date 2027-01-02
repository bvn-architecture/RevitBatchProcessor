//! Scripts sent to the server for a project, and the live session which runs them.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::{Entry, Server};
use crate::context;
use crate::project::is_inside;
use crate::project::FileSet;
use crate::provider::folder_files;
use crate::report::RunState;
use crate::task::{FileSource, Live, OpenOptions, Worksets};

/// The server's script which waits for requests; it lives beside the wrapper.
const LOOP_SCRIPT: &str = "session_loop.py";
const IDLE_MINUTES: u64 = 30;
const REQUEST_SECONDS: u64 = 1200;
/// Written in the run folder, so that a session's history outlasts the server.
const HISTORY: &str = "session.json";

type Failure = (StatusCode, String);

fn bad(message: impl ToString) -> Failure {
    (StatusCode::BAD_REQUEST, message.to_string())
}

fn internal(error: impl ToString) -> Failure {
    (StatusCode::INTERNAL_SERVER_ERROR, error.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestState {
    Waiting,
    Running,
    Succeeded,
    Failed,
    /// The session ended before it was finished.
    NotFinished,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Request {
    pub number: u32,
    pub script: String,
    pub state: RequestState,
    pub message: Option<String>,
    pub output_folder: PathBuf,
    /// Where its output starts in the console of the session's file.
    pub console_from: u64,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct History {
    /// Whether Revit has the model open and is waiting.
    pub ready: bool,
    pub requests: Vec<Request>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionView {
    pub project: String,
    pub file: PathBuf,
    #[serde(flatten)]
    pub history: History,
}

pub(super) fn view(entry: &Entry) -> Option<SessionView> {
    entry.task.live.as_ref()?;
    let file = match &entry.task.files {
        FileSource::List(files) => files.first()?.clone(),
        _ => return None,
    };
    Some(SessionView {
        project: entry.task.context.as_ref()?.project.clone(),
        file,
        history: entry.history.clone(),
    })
}

pub(super) fn load_history(run_folder: &Path) -> History {
    let mut history: History = super::read_json(&run_folder.join(HISTORY)).unwrap_or_default();
    finish(&mut history);
    history
}

/// Whatever has not finished by now never will.
fn finish(history: &mut History) {
    history.ready = false;
    for request in &mut history.requests {
        if matches!(request.state, RequestState::Waiting | RequestState::Running) {
            request.state = RequestState::NotFinished;
        }
    }
}

fn save(run_folder: &Path, history: &History) {
    let written = serde_json::to_vec_pretty(history)
        .map_err(std::io::Error::from)
        .and_then(|json| std::fs::write(run_folder.join(HISTORY), json));
    if let Err(error) = written {
        eprintln!(
            "cannot save the session in {}: {error}",
            run_folder.display()
        );
    }
}

/// Takes what the report says about the session's requests.
pub(super) fn follow(entry: &mut Entry, run_folder: &Path) {
    if entry.task.live.is_none() {
        return;
    }
    let activity = entry.report.files.first().and_then(|f| f.activity.as_ref());
    if let Some(session) = activity.and_then(|a| a.session.as_ref()) {
        entry.history.ready = true;
        for outcome in &session.requests {
            let number = outcome.number;
            let Some(request) = entry
                .history
                .requests
                .iter_mut()
                .find(|r| r.number == number)
            else {
                continue;
            };
            request.state = match outcome.ok {
                None => RequestState::Running,
                Some(true) => RequestState::Succeeded,
                Some(false) => RequestState::Failed,
            };
            request.message = outcome.message.clone();
        }
    }
    if !matches!(entry.report.state, RunState::Queued | RunState::Running) {
        finish(&mut entry.history);
    }
    save(run_folder, &entry.history);
}

fn is_active(entry: &Entry) -> bool {
    entry.task.live.is_some() && matches!(entry.report.state, RunState::Queued | RunState::Running)
}

/// A name a client may give a script: relative, `.py`, and nothing a file system reads
/// as something else.
pub(super) fn script_name(name: &str) -> Result<PathBuf, Failure> {
    let part_is_plain = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "_- .".contains(c))
    };
    let path = PathBuf::from(name);
    if name.ends_with(".py") && name.split('/').all(part_is_plain) && is_inside(&path) {
        Ok(path)
    } else {
        Err(bad(format!(
            "a script is named like checks/walls.py: letters, digits, spaces, `_`, `-` and `.`, not {name}"
        )))
    }
}

impl Server {
    /// Where the scripts sent for a project are kept. The project must exist.
    pub(super) fn scripts_folder(&self, project: &str) -> Result<PathBuf, Failure> {
        self.catalogue()?
            .project(project)
            .map_err(|e| (StatusCode::NOT_FOUND, format!("{e:#}")))?;
        Ok(self
            .settings
            .data_folder
            .join("project-scripts")
            .join(project))
    }

    /// Whether the task is a session, whose script and folders are the server's own.
    pub(super) fn own_paths(&self, live: bool) -> Vec<PathBuf> {
        if !live {
            return Vec::new();
        }
        let wrapper = self.settings.runner.wrapper_script.parent();
        wrapper
            .into_iter()
            .map(Path::to_path_buf)
            .chain([self.settings.data_folder.join("project-scripts")])
            .filter_map(|p| p.canonicalize().ok())
            .collect()
    }

    fn start_session(&self, project: &str, start: Start) -> Result<String, Failure> {
        let scripts = self.scripts_folder(project)?;
        std::fs::create_dir_all(&scripts).map_err(internal)?;
        let live = Live {
            // known only once the run has its id
            requests: PathBuf::new(),
            idle_s: start.idle_minutes.unwrap_or(IDLE_MINUTES).max(1) * 60,
            request_s: start.request_seconds.unwrap_or(REQUEST_SECONDS).max(1),
        };
        let loop_script = self
            .settings
            .runner
            .wrapper_script
            .with_file_name(LOOP_SCRIPT);
        let mut task = self
            .catalogue()?
            .compose_session(project, Path::new(&start.file), loop_script, live)
            .map_err(|e| bad(format!("{e:#}")))?;
        task.open = start.open.unwrap_or(OpenOptions {
            worksets: Worksets::OpenAll,
            ..OpenOptions::default()
        });
        task.python_path.push(scripts);
        // one at a time: it has the server until it ends
        let _starting = self.starting.lock().unwrap();
        if self.runs.lock().unwrap().values().any(is_active) {
            return Err((
                StatusCode::CONFLICT,
                "there is a session already".to_string(),
            ));
        }
        self.submit(task)
    }

    fn session_run(&self, run: Run) -> Result<(String, u32), Failure> {
        let (id, task) = {
            let runs = self.runs.lock().unwrap();
            let (id, entry) = runs
                .iter()
                .find(|(_, e)| is_active(e))
                .ok_or((StatusCode::CONFLICT, "there is no session".to_string()))?;
            (id.clone(), entry.task.clone())
        };
        let (Some(live), Some(project)) = (&task.live, &task.context) else {
            return Err(internal("the session has no project"));
        };
        let name = script_name(&run.script)?;
        let version = task.revit_version.unwrap_or_default();
        let sent = self.scripts_folder(&project.project)?;
        // a script sent for the project comes before one of the library
        let script = if sent.join(&name).is_file() {
            sent.join(&name)
        } else {
            self.catalogue()?
                .library_script(&name, version)
                .map_err(|e| (StatusCode::NOT_FOUND, format!("{e:#}")))?
        };
        if live.requests.join("end").exists() {
            return Err((StatusCode::CONFLICT, "the session is ending".to_string()));
        }

        let mut context = project.clone();
        context.outputs = self.outputs(&context);
        let output_folder = context::new_output_folder(&context.output).map_err(internal)?;
        let mut folders = vec![sent, context.library.clone()];
        folders.extend(task.python_path.iter().cloned());
        folders.extend(
            self.settings
                .runner
                .wrapper_script
                .parent()
                .map(Path::to_path_buf),
        );

        // Numbered and written under the lock: the session takes them in order.
        let mut runs = self.runs.lock().unwrap();
        let entry = runs
            .get_mut(&id)
            .filter(|e| is_active(e))
            .ok_or((StatusCode::CONFLICT, "the session has ended".to_string()))?;
        let number = entry.history.requests.len() as u32 + 1;
        let file = |suffix: &str| live.requests.join(format!("{number:04}{suffix}"));
        std::fs::create_dir_all(&live.requests).map_err(internal)?;
        context::write(
            &context,
            &file(".context.txt"),
            &output_folder,
            &live.requests,
        )
        .map_err(internal)?;
        let console = self
            .run_folder(&id)
            .join("work/file-0001/attempt-1/stdout.log");
        let console_from = std::fs::metadata(console).map_or(0, |m| m.len());
        let request = json!({
            "number": number,
            "script": script,
            "context": file(".context.txt"),
            "folders": folders,
            "keep_changes": run.keep_changes,
        });
        // renamed into place, so the session never reads half a request
        std::fs::write(file(".tmp"), request.to_string()).map_err(internal)?;
        std::fs::rename(file(".tmp"), file(".json")).map_err(internal)?;
        entry.history.requests.push(Request {
            number,
            script: run.script,
            state: RequestState::Waiting,
            message: None,
            output_folder,
            console_from,
        });
        save(&self.run_folder(&id), &entry.history);
        Ok((id, number))
    }

    /// Ends the session once it has done what it was asked. One still queued is cancelled.
    fn end_session(&self) -> Result<(), Failure> {
        let found = self
            .runs
            .lock()
            .unwrap()
            .iter()
            .find(|(_, e)| is_active(e))
            .and_then(|(id, e)| Some((id.clone(), e.report.state, e.task.live.clone()?)));
        let Some((id, state, live)) = found else {
            return Err((StatusCode::CONFLICT, "there is no session".to_string()));
        };
        if state == RunState::Queued {
            self.cancel(&id);
            return Ok(());
        }
        std::fs::create_dir_all(&live.requests).map_err(internal)?;
        std::fs::write(live.requests.join("end"), "").map_err(internal)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    /// Relative to the project's root.
    file: String,
    /// All worksets are opened if absent, so that a script under test sees the whole model.
    open: Option<OpenOptions>,
    idle_minutes: Option<u64>,
    request_seconds: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Run {
    /// A script sent for the project, or one of the library.
    script: String,
    /// Leaves what the script changes in the open model, for the next request to build on.
    #[serde(default)]
    keep_changes: bool,
}

async fn start(
    State(server): State<Arc<Server>>,
    UrlPath(project): UrlPath<String>,
    Json(body): Json<Start>,
) -> Response {
    super::http::created(server.start_session(&project, body))
}

async fn run(State(server): State<Arc<Server>>, Json(body): Json<Run>) -> Response {
    match server.session_run(body) {
        Ok((id, number)) => (
            StatusCode::CREATED,
            Json(json!({ "id": id, "number": number })),
        )
            .into_response(),
        Err(error) => error.into_response(),
    }
}

async fn end(State(server): State<Arc<Server>>) -> Response {
    match server.end_session() {
        Ok(()) => StatusCode::ACCEPTED.into_response(),
        Err(error) => error.into_response(),
    }
}

/// The session which is queued or running; `null` if there is none.
async fn current(State(server): State<Arc<Server>>) -> Response {
    let runs = server.runs.lock().unwrap();
    let found = runs.iter().find(|(_, e)| is_active(e)).and_then(|(id, e)| {
        let session = view(e)?;
        Some(json!({ "id": id, "state": e.report.state, "session": session }))
    });
    Json(found).into_response()
}

fn list_into(folder: &Path, prefix: &str, names: &mut Vec<String>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        if entry.file_type()?.is_dir() {
            list_into(&entry.path(), &format!("{name}/"), names)?;
        } else if name.ends_with(".py") {
            names.push(name);
        }
    }
    Ok(())
}

/// Files a session can open, relative to the project's root: those of its file sets, and those
/// earlier runs have worked on, as a set chosen by a script can only be known from them.
async fn list_files(
    State(server): State<Arc<Server>>,
    UrlPath(project): UrlPath<String>,
) -> Response {
    let listed = server.catalogue().and_then(|catalogue| {
        let project = catalogue
            .project(&project)
            .map_err(|e| (StatusCode::NOT_FOUND, format!("{e:#}")))?;
        let mut files: Vec<PathBuf> = Vec::new();
        for set in project.files.values() {
            match set {
                FileSet::List(listed) => files.extend(listed.iter().map(|f| project.root.join(f))),
                // a folder which cannot be read has nothing to offer
                FileSet::Folder { path, recursive } => files
                    .extend(folder_files(&project.root.join(path), *recursive).unwrap_or_default()),
                FileSet::Script(_) => {}
            }
        }
        for entry in server.runs.lock().unwrap().values() {
            files.extend(entry.report.files.iter().map(|f| f.path.clone()));
        }
        let names: BTreeSet<String> = files
            .iter()
            .filter(|file| file.is_file())
            .filter_map(|file| file.strip_prefix(&project.root).ok())
            .map(|inside| inside.to_string_lossy().into_owned())
            .collect();
        Ok(names)
    });
    match listed {
        Ok(names) => Json(names).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn list_scripts(
    State(server): State<Arc<Server>>,
    UrlPath(project): UrlPath<String>,
) -> Response {
    let listed = server.scripts_folder(&project).and_then(|folder| {
        let mut names = Vec::new();
        if folder.is_dir() {
            list_into(&folder, "", &mut names).map_err(internal)?;
        }
        names.sort();
        Ok(names)
    });
    match listed {
        Ok(names) => Json(names).into_response(),
        Err(error) => error.into_response(),
    }
}

/// The path of a sent script, which may not exist.
fn sent_script(server: &Server, project: &str, name: &str) -> Result<PathBuf, Failure> {
    let name = script_name(name)?;
    Ok(server.scripts_folder(project)?.join(name))
}

async fn read_script(
    State(server): State<Arc<Server>>,
    UrlPath((project, name)): UrlPath<(String, String)>,
) -> Response {
    let read = sent_script(&server, &project, &name)
        .and_then(|path| std::fs::read(path).map_err(|e| (StatusCode::NOT_FOUND, e.to_string())));
    match read {
        Ok(text) => ([("content-type", "text/plain; charset=utf-8")], text).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn write_script(
    State(server): State<Arc<Server>>,
    UrlPath((project, name)): UrlPath<(String, String)>,
    body: Bytes,
) -> Response {
    let written = sent_script(&server, &project, &name).and_then(|path| {
        std::str::from_utf8(&body).map_err(|_| bad("a script must be UTF-8 text"))?;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(internal)?;
        }
        std::fs::write(path, &body).map_err(internal)
    });
    match written {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => error.into_response(),
    }
}

async fn delete_script(
    State(server): State<Arc<Server>>,
    UrlPath((project, name)): UrlPath<(String, String)>,
) -> Response {
    let deleted = sent_script(&server, &project, &name).and_then(|path| {
        std::fs::remove_file(path).map_err(|e| (StatusCode::NOT_FOUND, e.to_string()))
    });
    match deleted {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => error.into_response(),
    }
}

pub(super) fn routes() -> Router<Arc<Server>> {
    Router::new()
        .route("/session", get(current))
        .route("/projects/{project}/files", get(list_files))
        .route("/session/run", post(run))
        .route("/session/end", post(end))
        .route("/projects/{project}/session", post(start))
        .route("/projects/{project}/scripts", get(list_scripts))
        .route(
            "/projects/{project}/scripts/{*path}",
            get(read_script).put(write_script).delete(delete_script),
        )
}
