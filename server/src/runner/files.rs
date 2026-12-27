//! The files of a run, and the Revit instances which work through them.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::attempt::{run_file, Attempt};
use super::{publish, RunnerConfig, POLL_INTERVAL};
use crate::report::{Activity, FileState, Report};
use crate::task::{Task, Then};

/// The files of one run, shared by the Revit instances working through them.
pub(super) struct Files<'a> {
    pub(super) config: &'a RunnerConfig,
    pub(super) task: &'a Task,
    pub(super) run_folder: &'a Path,
    pub(super) context_file: Option<&'a Path>,
    pub(super) deadline: Option<Instant>,
    pub(super) cancel: &'a CancellationToken,
    pub(super) on_change: &'a (dyn Fn(&Report) + Send + Sync),
    pub(super) report: Mutex<Report>,
    /// The index of the next file nobody has taken.
    pub(super) next: AtomicUsize,
    pub(super) aborted: AtomicBool,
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
    pub(super) async fn work(&self, instance: u32) {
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
