//! Turns a task's file source into the list of files to process.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use process_wrap::tokio::{CommandWrap, KillOnDrop};
use tokio::io::AsyncReadExt;

use crate::task::FileSource;

pub async fn resolve(source: &FileSource, working_folder: &Path) -> Result<Vec<PathBuf>> {
    let files = match source {
        FileSource::List(files) => files.clone(),
        FileSource::Folder { path, recursive } => {
            let mut files = Vec::new();
            scan(path, *recursive, &mut files)?;
            files.sort();
            files
        }
        FileSource::Command {
            program,
            args,
            timeout_s,
        } => from_command(program, args, *timeout_s, working_folder).await?,
        // the runner runs these, as it has the Python to do it with
        FileSource::Script(_) => bail!("a file list script cannot be run here"),
        FileSource::Gathered(_) => bail!("a gathered list cannot be read here"),
    };
    Ok(files)
}

/// The Revit files of a folder.
pub fn folder_files(folder: &Path, recursive: bool) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    scan(folder, recursive, &mut found)?;
    Ok(found)
}

fn scan(folder: &Path, recursive: bool, found: &mut Vec<PathBuf>) -> Result<()> {
    let entries = std::fs::read_dir(folder)
        .with_context(|| format!("cannot read folder {}", folder.display()))?;
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            if recursive {
                scan(&path, recursive, found)?;
            }
        } else if is_revit_file(&path) {
            found.push(path);
        }
    }
    Ok(())
}

/// `.rvt` and `.rfa`, leaving out Revit's numbered backups such as `model.0001.rvt`.
fn is_revit_file(path: &Path) -> bool {
    let is_revit = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("rvt") || e.eq_ignore_ascii_case("rfa"));
    let is_backup = path
        .file_stem()
        .map(Path::new)
        .and_then(Path::extension)
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.len() == 4 && e.bytes().all(|b| b.is_ascii_digit()));
    is_revit && !is_backup
}

async fn from_command(
    program: &str,
    args: &[String],
    timeout_s: u64,
    working_folder: &Path,
) -> Result<Vec<PathBuf>> {
    let mut command = CommandWrap::with_new(program, |c| {
        c.args(args)
            .current_dir(working_folder)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
    });
    command.wrap(KillOnDrop);
    let mut child = command
        .spawn()
        .with_context(|| format!("cannot start file provider `{program}`"))?;
    let mut stdout = child.stdout().take().context("provider has no stdout")?;
    let mut output = String::new();
    let finished = async {
        stdout.read_to_string(&mut output).await?;
        child.wait().await
    };
    let status = tokio::time::timeout(Duration::from_secs(timeout_s), finished)
        .await
        .with_context(|| format!("file provider did not finish within {timeout_s}s"))??;
    if !status.success() {
        bail!("file provider failed with {status}");
    }
    Ok(output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| working_folder.join(line))
        .collect())
}
