//! What can be seen of the runs.

use serde::Serialize;

use super::{session, Entry, Server, SessionView};
use crate::report::{Report, RunState};

const RECENT_RUNS: usize = 20;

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

    pub(super) fn status(&self) -> Status {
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
pub(super) struct Status {
    current: Option<RunView>,
    queued: Vec<RunView>,
    recent: Vec<RunView>,
}
