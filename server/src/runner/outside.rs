//! What runs outside Revit: file list, `before` and `after` scripts. Also how a process is started so
//! that stopping it stops everything it started.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result};
use process_wrap::tokio::{CommandWrap, KillOnDrop};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::{RunnerConfig, LIST_LOG};
use crate::cloud;
use crate::context;
use crate::provider;
use crate::task::{FileSource, Task};

const LIST_TIMEOUT_S: u64 = 600;

/// The task's files, from its script if that is how they are chosen.
pub(super) async fn find_files(
    config: &RunnerConfig,
    task: &Task,
    run_folder: &Path,
    context_file: Option<&Path>,
    deadline: Option<Instant>,
    cancel: &CancellationToken,
) -> Result<Vec<PathBuf>> {
    if let FileSource::Gathered(from) = &task.files {
        let folder = task.context.as_ref().and_then(|c| c.outputs.get(from));
        let folder = folder.with_context(|| format!("there is no list from {from}"))?;
        let list = std::fs::read_to_string(folder.join(context::GATHERED_FILE))
            .with_context(|| format!("there is no list from {from}"))?;
        return Ok(list.lines().map(PathBuf::from).collect());
    }
    let FileSource::Script(script) = &task.files else {
        return provider::resolve(&task.files, run_folder).await;
    };
    let context_file = context_file.context("a file list script needs a project")?;
    let log = run_folder.join(LIST_LOG);
    let limit = LIST_TIMEOUT_S;
    run_python(
        config,
        task,
        script,
        &log,
        Some(context_file),
        limit,
        deadline,
        cancel,
    )
    .await
    .with_context(|| format!("file list script {}", script.display()))?;
    let selected = std::fs::read_to_string(run_folder.join(context::FILES_FILE))
        .context("the file list script did not call rbp.set_files")?;
    let root = task.context.as_ref().map(|c| c.root.clone());
    selected
        .lines()
        .map(|line| line.trim_start_matches('\u{feff}').trim())
        .filter(|line| !line.is_empty())
        .map(|line| {
            if !cloud::is_cloud(Path::new(line)) {
                return Ok(root.clone().unwrap_or_default().join(line));
            }
            match cloud::mistake(line) {
                Some(mistake) => anyhow::bail!(mistake),
                None => Ok(PathBuf::from(line)),
            }
        })
        .collect()
}

/// Runs a script outside Revit, adding its output to `log`.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_python(
    config: &RunnerConfig,
    task: &Task,
    script: &Path,
    log: &Path,
    context_file: Option<&Path>,
    limit_s: u64,
    deadline: Option<Instant>,
    cancel: &CancellationToken,
) -> Result<()> {
    let python = config.python.as_ref().context("no Python was given")?;
    let log_name = log.file_name().unwrap_or_default().to_string_lossy();
    let run_folder = log.parent().context("the log has no folder")?;
    let output = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)?;
    let errors = output.try_clone()?;
    let search_path = std::env::join_paths(&task.python_path)?;
    let mut command = CommandWrap::with_new(python, |c| {
        c.arg(script)
            .current_dir(script.parent().unwrap_or(run_folder))
            .env("IRONPYTHONPATH", &search_path)
            .env("PYTHONPATH", &search_path)
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .env("RBP_RUN_FOLDER", run_folder)
            .stdin(Stdio::null())
            .stdout(output)
            .stderr(errors);
        if let Some(file) = context_file {
            c.env("RBP_CONTEXT", file);
        }
    });
    kill_as_a_tree(&mut command);
    let mut child = command
        .spawn()
        .with_context(|| format!("cannot start {}", python.display()))?;

    let limit = Instant::now() + Duration::from_secs(limit_s);
    let limit = deadline.map_or(limit, |d| d.min(limit));
    let status = tokio::select! {
        status = child.wait() => Some(status?),
        _ = cancel.cancelled() => None,
        _ = tokio::time::sleep_until(limit) => None,
    };
    match status {
        Some(status) => {
            anyhow::ensure!(status.success(), "failed with {status}; see {log_name}");
            Ok(())
        }
        None => {
            child.start_kill()?;
            child.wait().await?;
            anyhow::bail!("stopped before it finished")
        }
    }
}

pub(super) fn kill_as_a_tree(command: &mut CommandWrap) {
    command.wrap(KillOnDrop);
    #[cfg(windows)]
    command.wrap(process_wrap::tokio::JobObject);
    #[cfg(unix)]
    command.wrap(process_wrap::tokio::ProcessGroup::leader());
}
