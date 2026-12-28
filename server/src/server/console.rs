//! Reading the logs of runs, a piece at a time, while they are still being written.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use axum::extract::{Path as UrlPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use super::Server;
use crate::report::RunState;
use crate::runner;

/// The most console output returned by one request.
const CONSOLE_CHUNK: u64 = 64 * 1024;

pub(super) fn routes() -> Router<Arc<Server>> {
    Router::new()
        .route("/runs/{id}/list/console", get(list_console))
        .route("/runs/{id}/files/{file}/console", get(console))
        .route("/runs/{id}/before/console", get(before_console))
        .route("/runs/{id}/after/console", get(after_console))
}

#[derive(Serialize)]
pub(super) struct Console {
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

impl Server {
    /// Whether a run has stopped writing. `None` if there is no such run.
    pub(super) fn finished(&self, id: &str) -> Option<bool> {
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

/// Output of the `before` scripts.
async fn before_console(
    State(server): State<Arc<Server>>,
    UrlPath(id): UrlPath<String>,
    Query(query): Query<ConsoleQuery>,
) -> Response {
    let Some(done) = server.finished(&id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let log = server.run_folder(&id).join("work").join(runner::BEFORE_LOG);
    Json(read_console(&log, query.from, done)).into_response()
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
