//! One attempt at one file: starting `BatchRvt.exe`, following what the wrapper script says,
//! and stopping it when it takes too long.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result};
use process_wrap::tokio::{ChildWrapper, CommandWrap};
use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::outside::kill_as_a_tree;
use super::{RunnerConfig, POLL_INTERVAL, REVIT_ARGUMENTS_VARIABLE};
use crate::host;
use crate::progress::Tail;
use crate::report::{Activity, FileState, RequestOutcome, ScriptPosition, SessionActivity};
use crate::task::{OpenMode, Task};

/// How long processes left behind by BatchRvt may run before they are stopped.
const LEFTOVER_GRACE: Duration = Duration::from_secs(60);
/// They are stopped this soon if no Revit is running, as then there is nothing to wait for.
const LEFTOVER_SETTLE: Duration = Duration::from_secs(5);
const REVIT_CHECK_INTERVAL: Duration = Duration::from_secs(2);

/// A line written by the wrapper script.
#[derive(Debug, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
enum Event {
    Started {
        /// The process id of the Revit running the scripts.
        #[serde(default)]
        pid: Option<u32>,
    },
    Script {
        name: String,
        number: u32,
        count: u32,
    },
    /// A live session is waiting for requests.
    Ready,
    Request {
        number: u32,
    },
    RequestDone {
        number: u32,
        ok: bool,
        #[serde(default)]
        message: String,
    },
    Finished {
        status: Status,
        #[serde(default)]
        message: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Ok,
    Error,
}

pub(super) struct Attempt {
    pub(super) state: FileState,
    pub(super) message: Option<String>,
}

impl Attempt {
    pub(super) fn new(state: FileState, message: impl Into<Option<String>>) -> Self {
        Self {
            state,
            message: message.into(),
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run_file(
    config: &RunnerConfig,
    task: &Task,
    model: &Path,
    folder: &Path,
    context_file: Option<&Path>,
    deadline: Option<Instant>,
    cancel: &CancellationToken,
    on_activity: &mut (dyn FnMut(&Activity) + Send),
) -> Result<Attempt> {
    let log_folder = folder.join("logs");
    std::fs::create_dir_all(&log_folder)?;
    let file_list = folder.join("files.txt");
    let job_file = folder.join("job.json");
    let events_file = folder.join("events.jsonl");
    std::fs::write(&file_list, format!("{}\n", model.display()))?;
    std::fs::write(
        &job_file,
        serde_json::to_vec_pretty(&json!({
            "events_path": events_file,
            "scripts": task.scripts,
            "python_path": task.python_path,
            "context_path": context_file,
            "session": task.live,
        }))?,
    )?;

    let stdout = std::fs::File::create(folder.join("stdout.log"))?;
    let stderr = std::fs::File::create(folder.join("stderr.log"))?;
    let mut command = CommandWrap::with_new(&config.batchrvt, |c| {
        c.arg("--file_list")
            .arg(&file_list)
            .arg("--task_script")
            .arg(&config.wrapper_script)
            .arg("--task_data")
            .arg(&job_file)
            .arg("--log_folder")
            .arg(&log_folder)
            .arg("--worksets")
            .arg(task.open.worksets.as_option())
            .arg(match task.open.mode {
                OpenMode::Detach => "--detach",
                OpenMode::CreateNewLocal => "--create_new_local",
            })
            .stdin(Stdio::null())
            .stdout(stdout)
            .stderr(stderr);
        if task.open.audit {
            c.arg("--audit");
        }
        if let Some(version) = task.revit_version {
            c.arg("--revit_version").arg(version.to_string());
        }
        match &config.revit_arguments {
            Some(arguments) => c.env(REVIT_ARGUMENTS_VARIABLE, arguments),
            None => c.env_remove(REVIT_ARGUMENTS_VARIABLE),
        };
    });
    // Revit is a child of BatchRvt.exe, so both must be killed together.
    kill_as_a_tree(&mut command);

    let mut child = command
        .spawn()
        .with_context(|| format!("cannot start {}", config.batchrvt.display()))?;
    let files = Watched {
        events: events_file,
        console: Tail::new(folder.join("stdout.log")),
    };
    monitor(&mut *child, task, files, deadline, cancel, on_activity).await
}

/// What `monitor` reads while a file is processed.
struct Watched {
    events: PathBuf,
    console: Tail,
}

/// Waits for the process tree to end, enforcing the time limits.
///
/// The startup limit matters: BatchRvt restarts Revit without limit if Revit exits
/// before it begins on a file.
async fn monitor(
    child: &mut dyn ChildWrapper,
    task: &Task,
    mut files: Watched,
    deadline: Option<Instant>,
    cancel: &CancellationToken,
    on_activity: &mut (dyn FnMut(&Activity) + Send),
) -> Result<Attempt> {
    let mut activity = Activity::default();
    // Events already handled, as the whole file is read each time.
    let mut seen = 0;
    let seconds = Duration::from_secs;
    let mut limit = Instant::now() + seconds(task.timeouts.startup_s);
    let mut started = false;
    let mut outcome: Option<Attempt> = None;
    let mut batchrvt_gone: Option<Instant> = None;
    let mut revit_checked: Option<Instant> = None;
    let mut revit_pid = None;
    // The session ends itself when idle; this is in case it cannot.
    let idle_limit = seconds(task.live.as_ref().map_or(0, |l| l.idle_s) + 60);
    let request_limit = seconds(task.live.as_ref().map_or(0, |l| l.request_s));
    let mut request = None;

    loop {
        // Check for exit before reading, so the last events cannot be missed.
        let mut exited = child.try_wait()?.is_some();
        // On Windows the above waits for every process BatchRvt started, and helpers
        // started by Revit can outlive it by a long time.
        if !exited && child.inner_mut().try_wait()?.is_some() {
            let since = *batchrvt_gone.get_or_insert_with(Instant::now);
            let check_due = since.elapsed() >= LEFTOVER_SETTLE
                && revit_checked.is_none_or(|at| at.elapsed() >= REVIT_CHECK_INTERVAL);
            let revit_running = if check_due {
                revit_checked = Some(Instant::now());
                // Only this Revit matters, if it is known; others may be at work.
                match revit_pid {
                    Some(pid) => host::revit_is_running(pid).await.map(usize::from),
                    None => host::count_revit_processes().await,
                }
            } else {
                None
            };
            if stop_leftovers(since.elapsed(), revit_running) {
                child.start_kill()?;
                child.wait().await?;
                exited = true;
            }
        }

        let before = activity.clone();
        let events = read_events(&files.events)?;
        let new = events.len().saturating_sub(seen);
        seen = events.len();
        for event in events.into_iter().skip(seen - new) {
            match event {
                Event::Started { pid } if !started => {
                    revit_pid = pid;
                    started = true;
                    limit = Instant::now() + seconds(task.timeouts.per_file_s);
                }
                Event::Script {
                    name,
                    number,
                    count,
                } => {
                    activity = Activity {
                        script: Some(ScriptPosition {
                            name,
                            number,
                            count,
                        }),
                        progress: None,
                        session: None,
                    };
                }
                Event::Ready => {
                    activity.session = Some(SessionActivity::default());
                    limit = Instant::now() + idle_limit;
                }
                Event::Request { number } => {
                    let session = activity.session.get_or_insert_default();
                    session.requests.push(RequestOutcome {
                        number,
                        ok: None,
                        message: None,
                    });
                    request = Some(number);
                    limit = Instant::now() + request_limit;
                }
                Event::RequestDone {
                    number,
                    ok,
                    message,
                } => {
                    let session = activity.session.get_or_insert_default();
                    if let Some(done) = session.requests.iter_mut().find(|r| r.number == number) {
                        done.ok = Some(ok);
                        done.message = (!message.is_empty()).then_some(message);
                    }
                    request = None;
                    limit = Instant::now() + idle_limit;
                }
                Event::Finished { status, message } if outcome.is_none() => {
                    let state = match status {
                        Status::Ok => FileState::Succeeded,
                        Status::Error => FileState::ScriptError,
                    };
                    outcome = Some(Attempt::new(state, message));
                    limit = Instant::now() + seconds(task.timeouts.exit_grace_s);
                }
                _ => {}
            }
        }

        // Before the first script, lines of this shape are RBP's own output.
        if let Some(progress) = files.console.latest() {
            if started {
                activity.progress = Some(progress);
            }
        }
        if activity != before {
            on_activity(&activity);
        }

        if exited {
            return Ok(outcome.unwrap_or_else(|| {
                if started {
                    Attempt::new(
                        FileState::RevitCrashed,
                        "the process ended while a script was running".to_string(),
                    )
                } else {
                    Attempt::new(
                        FileState::NotStarted,
                        "the process ended before any script started; see the logs".to_string(),
                    )
                }
            }));
        }

        let now = Instant::now();
        let stop = if cancel.is_cancelled() {
            Some(Attempt::new(FileState::Cancelled, None))
        } else if deadline.is_some_and(|d| now >= d) {
            Some(Attempt::new(
                FileState::TimedOut,
                "the task time limit was reached".to_string(),
            ))
        } else if now >= limit {
            let message = if let Some(number) = request {
                format!(
                    "request {number} did not finish within {}s",
                    request_limit.as_secs()
                )
            } else if started {
                format!(
                    "scripts did not finish within {}s",
                    task.timeouts.per_file_s
                )
            } else {
                format!("no script started within {}s", task.timeouts.startup_s)
            };
            Some(Attempt::new(FileState::TimedOut, message))
        } else {
            None
        };
        if let Some(stop) = stop {
            child.start_kill()?;
            child.wait().await?;
            // Scripts which had already finished keep their result.
            return Ok(outcome.unwrap_or(stop));
        }

        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Whether to stop what BatchRvt left behind, `since` it exited. `revit_running` counts
/// its Revit if that is known, else every Revit on the machine; `None` if that was not looked
/// up or cannot be told.
fn stop_leftovers(since: Duration, revit_running: Option<usize>) -> bool {
    since >= LEFTOVER_GRACE || (since >= LEFTOVER_SETTLE && revit_running == Some(0))
}

/// Every complete line so far. A line still being written is left for the next poll.
fn read_events(path: &Path) -> Result<Vec<Event>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        // Windows can refuse a read while the writer has the file open.
        Err(_) => return Ok(Vec::new()),
    };
    let complete = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    Ok(String::from_utf8_lossy(&bytes[..complete])
        .lines()
        .filter_map(|line| serde_json::from_str(line.trim_start_matches('\u{feff}')).ok())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftovers_get_the_full_wait_only_while_revit_runs() {
        let after = |s, revit| stop_leftovers(Duration::from_secs(s), revit);
        assert!(!after(4, Some(0)));
        assert!(after(5, Some(0)));
        assert!(!after(59, Some(1)));
        assert!(!after(59, None));
        assert!(after(60, Some(1)));
        assert!(after(60, None));
    }
}
