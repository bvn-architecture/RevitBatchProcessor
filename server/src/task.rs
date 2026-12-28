//! The task description, as read from JSON.
//!
//! Unknown keys are rejected so that a typo, or a setting which is not supported yet,
//! is never silently ignored.

use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub name: String,
    pub files: FileSource,
    /// Only lists its files, for later steps to work on; no script runs in Revit.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gather: bool,
    /// Run in order on each file. The first failure stops the remaining scripts for that file.
    pub scripts: Vec<PathBuf>,
    /// Folders added to the search path of every script, for shared libraries.
    #[serde(default)]
    pub python_path: Vec<PathBuf>,
    /// Run in order, outside Revit, before the files are looked for. If one fails, no file
    /// is opened.
    #[serde(default)]
    pub before: Vec<PathBuf>,
    /// Run in order, outside Revit, once the files are done. Skipped if no file
    /// succeeded, or if the run was stopped early, unless `after_always` is set.
    #[serde(default)]
    pub after: Vec<PathBuf>,
    /// Runs the `after` scripts however the run went, unless it was cancelled.
    #[serde(default)]
    pub after_always: bool,
    #[serde(default)]
    pub open: OpenOptions,
    /// Revit version to use for every file. Defaults to the version each file was saved in.
    #[serde(default)]
    pub revit_version: Option<u16>,
    #[serde(default)]
    pub timeouts: Timeouts,
    #[serde(default)]
    pub on_failure: OnFailure,
    /// Revit instances which may work on the files at the same time. The server has its own
    /// upper limit.
    #[serde(default = "one")]
    pub instances: u32,
    /// Seconds between starting one instance and the next. The server's setting if absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_stagger_s: Option<u64>,
    /// Set for a live session, whose one script waits for others to run. Never accepted
    /// from a client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<Live>,
    /// Set for a project's task. Never accepted from a client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<RunContext>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RunContext {
    pub project: String,
    pub task: String,
    pub root: PathBuf,
    /// Each run gets a new folder in this one.
    pub output: PathBuf,
    pub library: PathBuf,
    /// Set if the task is a block made on the web page: its folder, whose scripts are copied
    /// as the library's are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub block: Option<PathBuf>,
    pub values: std::collections::BTreeMap<String, String>,
    /// Set if this run is a step of a chain.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chain: Option<ChainStep>,
    /// The output folders of other tasks on this project, filled in as the run starts.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub outputs: std::collections::BTreeMap<String, PathBuf>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Live {
    /// Where requests are put for the session to take.
    pub requests: PathBuf,
    /// The session ends after this long without a request.
    pub idle_s: u64,
    /// The longest one request may take.
    pub request_s: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
pub struct ChainStep {
    /// The id of the chain's first run, shared by all its steps.
    pub id: String,
    pub name: String,
    /// Counts from 1.
    pub step: u32,
    pub of: u32,
}

pub(crate) fn one() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum FileSource {
    List(Vec<PathBuf>),
    Folder {
        path: PathBuf,
        #[serde(default)]
        recursive: bool,
    },
    /// A program which prints one file path per line.
    Command {
        program: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default = "default_provider_timeout")]
        timeout_s: u64,
    },
    /// A script of the library which calls `rbp.set_files`.
    Script(PathBuf),
    /// The list gathered by an earlier step, named by its task.
    Gathered(String),
}

fn default_provider_timeout() -> u64 {
    300
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct OpenOptions {
    pub mode: OpenMode,
    pub worksets: Worksets,
    pub audit: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenMode {
    #[default]
    Detach,
    CreateNewLocal,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Worksets {
    #[default]
    CloseAll,
    OpenAll,
    LastViewed,
}

impl Worksets {
    /// The value `BatchRvt.exe --worksets` expects.
    pub fn as_option(self) -> &'static str {
        match self {
            Worksets::CloseAll => "close_all",
            Worksets::OpenAll => "open_all",
            Worksets::LastViewed => "last_viewed",
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Timeouts {
    /// From starting `BatchRvt.exe` until the first script starts, so it includes opening the model.
    pub startup_s: u64,
    /// For all scripts on one file.
    pub per_file_s: u64,
    /// For the whole run. No limit if absent.
    pub task_s: Option<u64>,
    /// How long Revit may take to close after the scripts have finished.
    pub exit_grace_s: u64,
    /// For each `before` and `after` script.
    pub after_s: u64,
}

impl Default for Timeouts {
    fn default() -> Self {
        Self {
            startup_s: 900,
            per_file_s: 1800,
            task_s: None,
            exit_grace_s: 120,
            after_s: 1800,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct OnFailure {
    /// Off by default: repeating a script which changes a model can apply the change twice.
    pub retries: u32,
    pub then: Then,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Then {
    #[default]
    Continue,
    AbortTask,
}

impl Task {
    /// Loads a task file. Relative paths in it are relative to the folder which holds it.
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read task file {}", path.display()))?;
        let mut task: Task = serde_json::from_str(&text)
            .with_context(|| format!("invalid task file {}", path.display()))?;
        let base = std::path::absolute(path)?
            .parent()
            .map(Path::to_path_buf)
            .context("task file has no parent folder")?;
        task.resolve_paths(&base);
        task.validate()?;
        Ok(task)
    }

    pub fn resolve_paths(&mut self, base: &Path) {
        let resolve = |p: &mut PathBuf| {
            if p.is_relative() {
                *p = base.join(&*p);
            }
        };
        self.scripts.iter_mut().for_each(resolve);
        self.python_path.iter_mut().for_each(resolve);
        self.before.iter_mut().for_each(resolve);
        self.after.iter_mut().for_each(resolve);
        match &mut self.files {
            FileSource::List(files) => files.iter_mut().for_each(resolve),
            FileSource::Folder { path, .. } => resolve(path),
            FileSource::Script(path) => resolve(path),
            FileSource::Command { .. } | FileSource::Gathered(_) => {}
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(!self.name.trim().is_empty(), "name is empty");
        ensure!(!self.scripts.is_empty() || self.gather, "no scripts given");
        ensure!(self.instances > 0, "instances must be above 0");
        for folder in &self.python_path {
            ensure!(
                folder.is_dir(),
                "python_path folder not found: {}",
                folder.display()
            );
        }
        for script in self.scripts.iter().chain(&self.before).chain(&self.after) {
            ensure!(script.is_file(), "script not found: {}", script.display());
            let is_python = script
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("py"));
            if !is_python {
                bail!("only .py scripts are supported: {}", script.display());
            }
        }
        if let FileSource::List(files) = &self.files {
            ensure!(!files.is_empty(), "the file list is empty");
        }
        ensure!(
            self.timeouts.startup_s > 0,
            "timeouts.startup_s must be above 0"
        );
        ensure!(
            self.timeouts.after_s > 0,
            "timeouts.after_s must be above 0"
        );
        ensure!(
            self.timeouts.per_file_s > 0,
            "timeouts.per_file_s must be above 0"
        );
        Ok(())
    }
}
