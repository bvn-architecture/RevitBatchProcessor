//! What a run of a project's task prepares for its scripts: an output folder, a copy of the
//! scripts, and the file the `rbp` module reads.

use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

use crate::task::{FileSource, RunContext, Task};

/// Written in the run folder; `rbp.py` is told where through `RBP_CONTEXT`.
pub const CONTEXT_FILE: &str = "context.txt";
/// Where a file list script's `rbp.set_files` writes, in the run folder.
pub const FILES_FILE: &str = "selected-files.txt";

pub struct Prepared {
    /// The task, with its scripts replaced by the copies.
    pub task: Task,
    pub output_folder: PathBuf,
    /// The script library's git commit, if it is a repository.
    pub library_commit: Option<String>,
}

pub fn prepare(task: &Task, context: &RunContext, run_folder: &Path) -> Result<Prepared> {
    let output_folder = new_output_folder(&context.output)?;

    let mut task = task.clone();
    let copies = run_folder.join("scripts");
    let mut copy = |script: &mut PathBuf| -> Result<()> {
        *script = copy_script(&context.library, script, &copies)?;
        Ok(())
    };
    task.scripts.iter_mut().try_for_each(&mut copy)?;
    task.after.iter_mut().try_for_each(&mut copy)?;
    if let FileSource::Script(script) = &mut task.files {
        copy(script)?;
    }

    let mut lines = vec![
        format!("project={}", context.project),
        format!("task={}", context.task),
        format!("root={}", context.root.display()),
        format!("output_folder={}", output_folder.display()),
        format!("files_out={}", run_folder.join(FILES_FILE).display()),
    ];
    lines.extend(
        context
            .values
            .iter()
            .map(|(name, value)| format!("value.{name}={value}")),
    );
    lines.extend(
        context
            .outputs
            .iter()
            .map(|(task, folder)| format!("output_of.{task}={}", folder.display())),
    );
    std::fs::write(run_folder.join(CONTEXT_FILE), lines.join("\n") + "\n")?;

    Ok(Prepared {
        task,
        output_folder,
        library_commit: git_commit(&context.library),
    })
}

/// A folder for this run alone, named after the time.
fn new_output_folder(base: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(base).with_context(|| format!("cannot create {}", base.display()))?;
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H%M").to_string();
    for number in 1..1000 {
        let name = if number == 1 {
            stamp.clone()
        } else {
            format!("{stamp}-{number}")
        };
        let folder = base.join(name);
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e).context(format!("cannot create {}", folder.display())),
        }
    }
    anyhow::bail!("too many output folders in {}", base.display())
}

/// Copies the script's folder in the library (or just the script, if it is not in one), so
/// that a change to the library applies from the next run. Returns the copy's path.
fn copy_script(library: &Path, script: &Path, copies: &Path) -> Result<PathBuf> {
    let relative = script
        .strip_prefix(library)
        .with_context(|| format!("not in the script library: {}", script.display()))?;
    let mut parts = relative.components();
    let top = parts.next().context("empty script path")?;
    let target = copies.join(relative);
    std::fs::create_dir_all(copies)?;
    if parts.next().is_none() {
        std::fs::copy(script, &target)?;
    } else if !copies.join(top).exists() {
        copy_folder(&library.join(top), &copies.join(top))
            .with_context(|| format!("cannot copy {}", library.join(top).display()))?;
    }
    Ok(target)
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            if entry.file_name() != "__pycache__" {
                copy_folder(&entry.path(), &target)?;
            }
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Marked `+changes` if the library has files which are not committed.
fn git_commit(library: &Path) -> Option<String> {
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git")
            .arg("-C")
            .arg(library)
            .args(args)
            .output()
            .ok()?;
        done.status
            .success()
            .then(|| String::from_utf8_lossy(&done.stdout).trim().to_string())
    };
    let commit = git(&["rev-parse", "--short", "HEAD"])?;
    let changed = git(&["status", "--porcelain", "--", "."]).is_some_and(|s| !s.is_empty());
    Some(commit + if changed { "+changes" } else { "" })
}
