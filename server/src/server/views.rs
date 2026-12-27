//! What can be seen of the runs.

use serde::{Deserialize, Serialize};

use super::{session, Entry, Server, SessionView};
use crate::report::{Report, RunState};

const RECENT_RUNS: usize = 20;
/// The most returned when the recent runs are asked for by time.
const FILTERED_RUNS: usize = 100;

/// Which finished runs are wanted, by when they were queued, in milliseconds since 1970.
/// The page works out what a day is, as that depends on where the viewer is.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Range {
    /// From this time on.
    since: Option<u64>,
    /// Earlier than this time.
    until: Option<u64>,
}

impl Range {
    fn holds(&self, id: &str) -> bool {
        // An id is the time the run was queued.
        let Ok(at) = id.parse::<u64>() else {
            return false;
        };
        self.since.is_none_or(|since| at >= since) && self.until.is_none_or(|until| at < until)
    }

    fn limit(&self) -> usize {
        if self.since.is_none() && self.until.is_none() {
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
    /// Set if the run is a live session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionView>,
}

impl RunView {
    pub(super) fn of(id: &str, entry: &Entry) -> Self {
        Self {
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
            .map(|e| RunView::of(id, e))
    }

    pub(super) fn status(&self, range: &Range) -> Status {
        let runs = self.runs.lock().unwrap();
        let view = |(id, e): (&String, &Entry)| RunView::of(id, e);
        let in_state = |state: RunState| runs.iter().filter(move |(_, e)| e.report.state == state);
        let unfiltered = range.since.is_none() && range.until.is_none();
        let finished = || {
            runs.iter()
                .rev()
                .filter(|(_, e)| !matches!(e.report.state, RunState::Queued | RunState::Running))
                .filter(|(id, _)| unfiltered || range.holds(id))
        };
        Status {
            current: in_state(RunState::Running).next().map(view),
            queued: in_state(RunState::Queued).map(view).collect(),
            recent: finished().take(range.limit()).map(view).collect(),
            not_shown: finished().count().saturating_sub(range.limit()),
        }
    }
}

#[derive(Serialize)]
pub(super) struct Status {
    current: Option<RunView>,
    queued: Vec<RunView>,
    recent: Vec<RunView>,
    /// Finished runs within the range which are older than those in `recent`.
    not_shown: usize,
}
