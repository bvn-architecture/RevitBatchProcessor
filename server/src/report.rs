//! Run and file states. The report is what a client is shown, and is saved as `report.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::task::ChainStep;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    /// Waiting for earlier runs to finish.
    Queued,
    Running,
    /// Every file succeeded.
    Succeeded,
    /// The run finished, but at least one file did not succeed.
    Failed,
    /// Stopped early because of `on_failure.then = abort_task`.
    Aborted,
    TimedOut,
    Cancelled,
    /// The run could not be carried out, e.g. the file provider failed.
    Error,
    /// The server stopped during the run. It is not restarted automatically.
    Interrupted,
    /// The file set turned out to be empty.
    NothingToDo,
    /// A step of a chain whose earlier step did not succeed.
    Skipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileState {
    Pending,
    Running,
    Succeeded,
    ScriptError,
    TimedOut,
    RevitCrashed,
    /// The process ended before any script started.
    NotStarted,
    MissingFile,
    Cancelled,
    /// The server stopped while this file was being processed.
    Interrupted,
    /// Never attempted because the run ended early.
    Skipped,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct FileReport {
    pub path: PathBuf,
    pub state: FileState,
    pub attempts: u32,
    pub message: Option<String>,
    /// Folder holding the logs of the last attempt.
    pub log_folder: Option<PathBuf>,
    /// When the last attempt began, in milliseconds since 1970.
    #[serde(default)]
    pub started_ms: Option<u64>,
    /// What is happening now. Only set while the file is running.
    #[serde(default)]
    pub activity: Option<Activity>,
}

/// Where a running file has got to. Empty until the first script starts.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct Activity {
    pub script: Option<ScriptPosition>,
    /// The last progress line printed by the current script.
    pub progress: Option<Progress>,
    /// Set once a live session is waiting for requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionActivity>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
pub struct SessionActivity {
    /// The requests taken so far.
    pub requests: Vec<RequestOutcome>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct RequestOutcome {
    pub number: u32,
    /// `None` while it runs.
    pub ok: Option<bool>,
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ScriptPosition {
    pub name: String,
    pub number: u32,
    pub count: u32,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct Progress {
    pub label: Option<String>,
    pub current: u64,
    pub total: u64,
}

impl FileReport {
    pub fn pending(path: PathBuf) -> Self {
        Self {
            path,
            state: FileState::Pending,
            attempts: 0,
            message: None,
            log_folder: None,
            started_ms: None,
            activity: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Report {
    pub task: String,
    pub state: RunState,
    pub message: Option<String>,
    pub files: Vec<FileReport>,
    /// The run's own output folder, for a project's task.
    #[serde(default)]
    pub output_folder: Option<PathBuf>,
    #[serde(default)]
    pub library_commit: Option<String>,
    #[serde(default)]
    pub chain: Option<ChainStep>,
}

impl Report {
    /// Writes through a temporary file, so a reader never sees half a report.
    pub fn save(&self, run_folder: &Path) -> std::io::Result<()> {
        let temporary = run_folder.join("report.json.tmp");
        std::fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(temporary, run_folder.join("report.json"))
    }
}
