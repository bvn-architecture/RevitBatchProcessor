//! What can be seen of the runs.

use serde::{Deserialize, Serialize};

use std::collections::BTreeMap;
use std::path::Path;

use super::queue::project_of;
use super::{session, Entry, Server, SessionView};
use crate::report::{Report, RunState};
use crate::runner;

const RECENT_RUNS: usize = 20;
/// The most returned when the recent runs are asked for by time.
const FILTERED_RUNS: usize = 100;

/// Which finished runs are wanted: by how they ended, and by when they were queued, in
/// milliseconds since 1970. The page works out what a day is, as that depends on where the
/// viewer is.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Filter {
    /// From this time on.
    since: Option<u64>,
    /// Earlier than this time.
    until: Option<u64>,
    state: Option<RunState>,
}

impl Filter {
    fn is_empty(&self) -> bool {
        self.since.is_none() && self.until.is_none() && self.state.is_none()
    }

    fn holds(&self, id: &str, state: RunState) -> bool {
        if self.state.is_some_and(|wanted| wanted != state) {
            return false;
        }
        if self.since.is_none() && self.until.is_none() {
            return true;
        }
        // An id is the time the run was queued.
        let Ok(at) = id.parse::<u64>() else {
            return false;
        };
        self.since.is_none_or(|since| at >= since) && self.until.is_none_or(|until| at < until)
    }

    fn limit(&self) -> usize {
        if self.is_empty() {
            RECENT_RUNS
        } else {
            FILTERED_RUNS
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RunView {
    pub id: String,
    #[serde(flatten)]
    pub report: Report,
    /// There is output of a file list script to show.
    pub list_log: bool,
    pub before_log: bool,
    /// There is output of `after` scripts to show.
    pub after_log: bool,
    /// When a finished run ended, in milliseconds since 1970: when its report was last saved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_ms: Option<u64>,
    /// What a queued run waits for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting: Option<String>,
    /// Set if the run is a live session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionView>,
}

impl RunView {
    pub(super) fn of(id: &str, entry: &Entry, run_folder: &Path) -> Self {
        let work = run_folder.join("work");
        Self {
            list_log: work.join(runner::LIST_LOG).is_file(),
            before_log: work.join(runner::BEFORE_LOG).is_file(),
            after_log: work.join(runner::AFTER_LOG).is_file(),
            finished_ms: match entry.report.state {
                RunState::Queued | RunState::Running => None,
                _ => saved_ms(&work.join("report.json")),
            },
            waiting: None,
            id: id.to_string(),
            report: entry.report.clone(),
            session: session::view(entry),
        }
    }
}

impl Server {
    pub(super) fn view(&self, id: &str) -> Option<RunView> {
        self.runs
            .lock()
            .unwrap()
            .get(id)
            .map(|e| RunView::of(id, e, &self.run_folder(id)))
    }

    pub(super) fn status(&self, filter: &Filter) -> Status {
        let runs = self.runs.lock().unwrap();
        let view = |(id, e): (&String, &Entry)| RunView::of(id, e, &self.run_folder(id));
        let in_state = |state: RunState| runs.iter().filter(move |(_, e)| e.report.state == state);
        let finished = || {
            runs.iter()
                .rev()
                .filter(|(_, e)| !matches!(e.report.state, RunState::Queued | RunState::Running))
                .filter(|(id, e)| filter.holds(id, e.report.state))
        };
        let mut busy: BTreeMap<String, bool> = in_state(RunState::Running)
            .map(|(_, e)| (project_of(&e.task), true))
            .collect();
        let queued = in_state(RunState::Queued)
            .map(|(id, e)| {
                let project = project_of(&e.task);
                let behind = busy.insert(project.clone(), true).is_some();
                let mut run = view((id, e));
                run.waiting = Some(if !behind {
                    match self.slots.wanted(e.task.instances) {
                        1 => "a free Revit instance".to_string(),
                        wanted => format!("{wanted} free Revit instances"),
                    }
                } else if project.is_empty() {
                    "the run before it".to_string()
                } else {
                    format!("the run before it on {project}")
                });
                run
            })
            .collect();
        Status {
            running: in_state(RunState::Running).map(view).collect(),
            queued,
            revit: Revit {
                in_use: self.slots.in_use(),
                limit: self.slots.limit(),
            },
            recent: finished().take(filter.limit()).map(view).collect(),
            not_shown: finished().count().saturating_sub(filter.limit()),
        }
    }
}

#[derive(Serialize)]
pub(super) struct Status {
    /// Oldest first; several while there is room for them.
    running: Vec<RunView>,
    queued: Vec<RunView>,
    revit: Revit,
    recent: Vec<RunView>,
    /// Finished runs which match the filter but are older than those in `recent`.
    not_shown: usize,
}

/// The places for Revit on this machine.
#[derive(Serialize)]
struct Revit {
    in_use: usize,
    limit: usize,
}

fn saved_ms(file: &Path) -> Option<u64> {
    let saved = std::fs::metadata(file).ok()?.modified().ok()?;
    let since = saved.duration_since(std::time::UNIX_EPOCH).ok()?;
    u64::try_from(since.as_millis()).ok()
}
