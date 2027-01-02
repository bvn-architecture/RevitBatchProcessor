//! HTTP API, queue and front end. Runs are processed one at a time, oldest first.
//!
//! Each run is a folder: `submitted.json` holds the task, `work/` is the runner's folder.
//! Here is what the server holds and how it is loaded; its parts are in `server/`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use crate::project::Catalogue;
use crate::report::{FileReport, FileState, Report, RunState};
use crate::runner::RunnerConfig;
use crate::slots::Slots;
use crate::task::{FileSource, Task};

mod about;
mod blocks;
mod console;
mod flows;
mod http;
mod projects;
mod queue;
mod session;
mod settings;
mod views;

pub use http::router;
pub use session::{History, Request as SessionRequest, RequestState, SessionView};
pub use views::RunView;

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
    wake: Arc<Notify>,
    /// Shared by every run.
    slots: Arc<Slots>,
    /// Held while a session is started, so that there is only one.
    starting: Mutex<()>,
    /// Held while a project file is saved, so that two saves cannot both find it unchanged.
    saving: Mutex<()>,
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
            catalogue.blocks = std::path::absolute(&catalogue.blocks)?;
            std::fs::create_dir_all(&catalogue.blocks)
                .with_context(|| format!("cannot create {}", catalogue.blocks.display()))?;
            settings.script_roots.push(catalogue.blocks.canonicalize()?);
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
        let wake = Arc::new(Notify::new());
        let slots = Slots::new(settings.runner.max_instances, wake.clone());
        Ok(Arc::new(Self {
            settings,
            slots,
            runs: Mutex::new(runs),
            wake,
            starting: Mutex::new(()),
            saving: Mutex::new(()),
            shutdown: CancellationToken::new(),
        }))
    }

    /// Stops the current run and the worker. Queued runs are kept for next time.
    pub fn shut_down(&self) {
        self.shutdown.cancel();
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
