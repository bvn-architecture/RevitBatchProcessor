//! The queue: taking runs in, starting them oldest first, and cancelling them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::StatusCode;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use super::{interrupt, queued_report, Entry, History, Server};
use crate::report::{FileState, Report, RunState};
use crate::runner;
use crate::slots::Places;
use crate::task::{ChainStep, FileSource, RunContext, Task};

/// A run which is about to start.
struct Next {
    id: String,
    task: Task,
    cancel: CancellationToken,
    /// Its places for Revit, if it needs any.
    places: Option<Places>,
}

/// What a run must not overlap with. Tasks sent as they are, without a project, could touch
/// anything, so they share one.
pub(super) fn project_of(task: &Task) -> String {
    let context = task.context.as_ref();
    context.map(|c| c.project.clone()).unwrap_or_default()
}

impl Server {
    /// Processes the queue until [`Server::shut_down`]. Runs of different projects go side
    /// by side while there are places for Revit; see [`Server::next_run`].
    pub async fn work(self: Arc<Self>) {
        let mut going = JoinSet::new();
        while !self.shutdown.is_cancelled() {
            self.skip_broken_chains();
            while let Some(next) = self.next_run() {
                let server = self.clone();
                going.spawn(async move {
                    server
                        .run_one(&next.id, &next.task, &next.cancel, next.places)
                        .await;
                    server.wake.notify_one();
                });
            }
            tokio::select! {
                _ = self.wake.notified() => {}
                _ = self.shutdown.cancelled() => {}
                Some(_) = going.join_next() => {}
            }
        }
        while going.join_next().await.is_some() {}
    }

    /// The oldest run which can start now, marked as running. Runs of one project never
    /// overlap, as a later one may read what an earlier one writes, or open the same
    /// models. A run which needs Revit starts only when there is room for all its
    /// instances, and none which came later gets in ahead of it.
    fn next_run(&self) -> Option<Next> {
        let mut runs = self.runs.lock().unwrap();
        let mut busy: BTreeSet<String> = runs
            .values()
            .filter(|e| e.report.state == RunState::Running)
            .map(|e| project_of(&e.task))
            .collect();
        let mut waiting_for_room = false;
        for (id, entry) in runs.iter_mut() {
            if entry.report.state != RunState::Queued {
                continue;
            }
            // whether it starts or not, later runs of its project wait for it
            if !busy.insert(project_of(&entry.task)) {
                continue;
            }
            let places = if entry.task.gather {
                None
            } else if waiting_for_room {
                continue;
            } else {
                let places = self.slots.reserve(entry.task.instances);
                if places.is_none() {
                    waiting_for_room = true;
                    continue;
                }
                places
            };
            entry.report.state = RunState::Running;
            entry.cancel = self.shutdown.child_token();
            return Some(Next {
                id: id.clone(),
                task: entry.task.clone(),
                cancel: entry.cancel.clone(),
                places,
            });
        }
        None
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
    pub(super) fn outputs(&self, context: &RunContext) -> BTreeMap<String, PathBuf> {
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

    async fn run_one(
        &self,
        id: &str,
        task: &Task,
        cancel: &CancellationToken,
        places: Option<Places>,
    ) {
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
                let config = &self.settings.runner;
                runner::run_in_slots(config, task, &work, cancel, &update, &self.slots, places)
                    .await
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

    /// Whether this server is willing to run the task.
    pub(super) fn check(&self, task: &Task) -> Result<(), String> {
        task.validate().map_err(|e| format!("{e:#}"))?;
        let list_script = match &task.files {
            FileSource::Script(script) => Some(script),
            _ => None,
        };
        let used = task
            .scripts
            .iter()
            .chain(&task.before)
            .chain(&task.after)
            .chain(list_script);
        let own = self.own_paths(task.live.is_some());
        for path in used.clone().chain(&task.python_path) {
            if path.is_relative() {
                return Err(format!("paths must be absolute: {}", path.display()));
            }
        }
        if self.settings.runner.python.is_none() {
            if !(task.before.is_empty() && task.after.is_empty()) {
                return Err(
                    "`before` and `after` scripts are off; start the server with --python".into(),
                );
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

    pub(super) fn submit(&self, task: Task) -> Result<String, (StatusCode, String)> {
        Ok(self.submit_all(vec![task], None)?.remove(0))
    }

    /// Queues tasks one after another, with nothing in between: the steps of a chain if it
    /// is named. All are checked before any is queued.
    pub(super) fn submit_all(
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

    /// Repeats a run, or only the files of it which did not succeed.
    pub(super) fn again(
        &self,
        id: &str,
        failed_only: bool,
    ) -> Result<String, (StatusCode, String)> {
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

    pub(super) fn cancel(&self, id: &str) -> StatusCode {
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
}
