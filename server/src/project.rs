//! Projects and task templates: what a run is made from.
//!
//! A project says what is particular to it (Revit version, folders, files, values). A task
//! says what to do, and holds no project paths. [`Catalogue::compose`] joins one of each into the
//! [`Task`] the runner carries out. Names are the file names without `.json`.
//! Here is what the files may say; `project/` reads them and puts them together.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::task::{one, OnFailure, OpenOptions, Timeouts, Worksets};

mod compose;
mod read;

/// The task of a block made on the web page, in its folder.
pub const BLOCK_FILE: &str = "block.json";
/// The folder of such a block which holds its scripts.
pub const BLOCK_SCRIPTS: &str = "block";

/// The oldest Revit supported.
pub const OLDEST_REVIT: u16 = 2026;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub revit_version: u16,
    /// Relative paths in the project start here.
    pub root: PathBuf,
    /// Named sets of files, e.g. `models` and `families`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, FileSet>,
    /// Where output goes. Defaults to `_Output` in the root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<PathBuf>,
    /// Handed to scripts, e.g. a view name prefix.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
    /// The task templates which apply to this project.
    #[serde(default)]
    pub tasks: Vec<String>,
    /// The chains which apply to this project.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chains: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    /// Read by the scripts with `rbp.value`.
    pub name: String,
    pub label: String,
    /// What the scripts use if it is not set, to show on the page.
    #[serde(default)]
    pub default: String,
}

/// A chain put together on the web page, whose steps can change some of a task's settings.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Flow {
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub task: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instances: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_stagger_s: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_file_s: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worksets: Option<Worksets>,
    /// Over the project's values.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, String>,
}

impl Flow {
    /// A task may be in a flow more than once, e.g. to select files again.
    pub fn check(&self) -> Result<()> {
        ensure!(!self.steps.is_empty(), "the flow has no steps");
        Ok(())
    }

    /// The places, from 0, of the steps to leave out.
    pub fn skipped(&self, skip: &[Skip]) -> Result<BTreeSet<usize>> {
        let mut places = BTreeSet::new();
        for wanted in skip {
            match wanted {
                Skip::Step(number) => {
                    let place = number.checked_sub(1).filter(|p| *p < self.steps.len());
                    places.insert(place.with_context(|| format!("there is no step {number}"))?);
                }
                Skip::Task(name) => {
                    let found: Vec<usize> = (0..self.steps.len())
                        .filter(|i| &self.steps[*i].task == name)
                        .collect();
                    ensure!(!found.is_empty(), "there is no task {name} to skip");
                    places.extend(found);
                }
            }
        }
        Ok(places)
    }
}

/// A step to leave out: its number, counting from 1, or a task's name for every step of it.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Skip {
    Step(usize),
    Task(String),
}

impl From<Chain> for Flow {
    fn from(chain: Chain) -> Self {
        let step = |task| Step {
            task,
            ..Step::default()
        };
        Self {
            steps: chain.tasks.into_iter().map(step).collect(),
        }
    }
}

/// Tasks run one after another on a project.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chain {
    pub tasks: Vec<String>,
}

/// As [`FileSource`], without arbitrary programs: a script comes from the library.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum FileSet {
    List(Vec<PathBuf>),
    Folder {
        path: PathBuf,
        #[serde(default)]
        recursive: bool,
    },
    Script(PathBuf),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Template {
    /// Which of the project's file sets it works on.
    #[serde(default)]
    pub uses_files: String,
    /// Makes it a gathering task: its one script lists files outside Revit, and later
    /// steps which use this file set take that list.
    #[serde(default)]
    pub provides_files: Option<String>,
    /// Values its scripts read which a flow's step can set.
    #[serde(default)]
    pub settings: Vec<Setting>,
    #[serde(default)]
    pub needs_values: Vec<String>,
    /// What the web page calls it.
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// It saves, synchronises or moves the files it works on; said before it is run.
    #[serde(default)]
    pub changes_models: bool,
    /// Tasks whose output its scripts read with `rbp.output_of`.
    #[serde(default)]
    pub needs_output_of: Vec<String>,
    /// Relative to the script library.
    pub scripts: Vec<PathBuf>,
    /// Outside Revit, before anything else. See [`crate::task::Task::before`].
    #[serde(default)]
    pub before: Vec<PathBuf>,
    #[serde(default)]
    pub after: Vec<PathBuf>,
    #[serde(default)]
    pub after_always: bool,
    /// A gathering task whose list is of cloud models, which are opened live: said before a
    /// flow using it is run.
    #[serde(default)]
    pub cloud_models: bool,
    #[serde(default)]
    pub open: OpenOptions,
    #[serde(default)]
    pub timeouts: Timeouts,
    #[serde(default)]
    pub on_failure: OnFailure,
    #[serde(default = "one")]
    pub instances: u32,
    #[serde(default)]
    pub instance_stagger_s: Option<u64>,
}

/// Where projects, tasks and scripts are.
#[derive(Debug, Clone, Default)]
pub struct Catalogue {
    pub projects: PathBuf,
    pub tasks: PathBuf,
    pub chains: PathBuf,
    /// Flows saved from the web page.
    pub flows: PathBuf,
    /// Blocks made on the web page.
    pub blocks: PathBuf,
    pub library: PathBuf,
    /// Shared libraries (e.g. duHast) for each Revit version.
    pub libraries: BTreeMap<u16, Vec<PathBuf>>,
}

/// Whether a relative path stays inside the folder it is joined to.
pub fn is_inside(path: &Path) -> bool {
    path.components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
}
