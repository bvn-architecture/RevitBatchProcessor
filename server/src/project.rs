//! Projects and task templates: what a run is made from.
//!
//! A project says what is particular to it (Revit version, folders, files, values). A task
//! says what to do, and holds no project paths. [`compose`] joins one of each into the
//! [`Task`] the runner carries out. Names are the file names without `.json`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::task::{
    one, FileSource, Live, OnFailure, OpenOptions, RunContext, Task, Timeouts, Worksets,
};

/// The oldest Revit supported.
pub const OLDEST_REVIT: u16 = 2026;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub revit_version: u16,
    /// Relative paths in the project start here.
    pub root: PathBuf,
    /// Named sets of files, e.g. `models` and `families`.
    #[serde(default)]
    pub files: BTreeMap<String, FileSet>,
    /// Where output goes. Defaults to `_Output` in the root.
    #[serde(default)]
    pub output: Option<PathBuf>,
    /// Handed to scripts, e.g. a view name prefix.
    #[serde(default)]
    pub values: BTreeMap<String, String>,
    /// The task templates which apply to this project.
    #[serde(default)]
    pub tasks: Vec<String>,
    /// The chains which apply to this project.
    #[serde(default)]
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
    pub fn check(&self) -> Result<()> {
        ensure!(!self.steps.is_empty(), "the flow has no steps");
        for (i, step) in self.steps.iter().enumerate() {
            ensure!(
                !self.steps[..i].iter().any(|s| s.task == step.task),
                "the flow has the task {} twice",
                step.task
            );
        }
        Ok(())
    }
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
#[derive(Debug, Clone, Deserialize)]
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
    /// Tasks whose output its scripts read with `rbp.output_of`.
    #[serde(default)]
    pub needs_output_of: Vec<String>,
    /// Relative to the script library.
    pub scripts: Vec<PathBuf>,
    #[serde(default)]
    pub after: Vec<PathBuf>,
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
    pub library: PathBuf,
    /// Shared libraries (e.g. duHast) for each Revit version.
    pub libraries: BTreeMap<u16, Vec<PathBuf>>,
}

impl Catalogue {
    /// The names of the project files, sorted.
    pub fn project_names(&self) -> Result<Vec<String>> {
        let entries = std::fs::read_dir(&self.projects)
            .with_context(|| format!("cannot read {}", self.projects.display()))?;
        let mut names: Vec<String> = entries
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
            })
            .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
            .collect();
        names.sort();
        Ok(names)
    }

    pub fn project(&self, name: &str) -> Result<Project> {
        let project: Project = load(&self.projects, name)?;
        ensure!(
            project.revit_version >= OLDEST_REVIT,
            "revit_version must be {OLDEST_REVIT} or later"
        );
        ensure!(
            project.root.is_absolute(),
            "root must be a full path: {}",
            project.root.display()
        );
        Ok(project)
    }

    pub fn template(&self, name: &str) -> Result<Template> {
        load(&self.tasks, name)
    }

    pub fn chain(&self, name: &str) -> Result<Chain> {
        let chain: Chain = load(&self.chains, name)?;
        ensure!(!chain.tasks.is_empty(), "the chain has no tasks");
        for (i, task) in chain.tasks.iter().enumerate() {
            ensure!(
                !chain.tasks[..i].contains(task),
                "the chain lists the task {task} twice"
            );
        }
        Ok(chain)
    }

    pub fn flow(&self, name: &str) -> Result<Flow> {
        let flow: Flow = load(&self.flows, name)?;
        flow.check()?;
        Ok(flow)
    }

    /// The earlier step of a flow which gathers the files `flow.steps[index]` uses.
    pub fn gatherer<'a>(&self, flow: &'a Flow, index: usize, skip: &[String]) -> Option<&'a str> {
        let uses = self.template(&flow.steps.get(index)?.task).ok()?.uses_files;
        flow.steps[..index]
            .iter()
            .rev()
            .filter(|step| !skip.contains(&step.task))
            .find(|step| {
                self.template(&step.task)
                    .is_ok_and(|t| t.provides_files.as_deref() == Some(&uses))
            })
            .map(|step| step.task.as_str())
    }

    /// One step of a flow on a project. A flow is not listed by a project: any can use it.
    pub fn compose_step(
        &self,
        project_name: &str,
        flow: &Flow,
        index: usize,
        skip: &[String],
    ) -> Result<Task> {
        let project = self
            .project(project_name)
            .with_context(|| format!("project {project_name}"))?;
        let step = flow.steps.get(index).context("no such step")?;
        let gathered = self.gatherer(flow, index, skip);
        let mut task =
            self.compose_task(project_name, &project, &step.task, &step.values, gathered)?;
        task.instances = step.instances.unwrap_or(task.instances);
        task.instance_stagger_s = step.instance_stagger_s.or(task.instance_stagger_s);
        task.timeouts.per_file_s = step.per_file_s.unwrap_or(task.timeouts.per_file_s);
        task.open.worksets = step.worksets.unwrap_or(task.open.worksets);
        task.validate()?;
        Ok(task)
    }

    pub fn compose_flow(
        &self,
        project_name: &str,
        flow: &Flow,
        skip: &[String],
    ) -> Result<Vec<Task>> {
        flow.check()?;
        let steps: Vec<Task> = flow
            .steps
            .iter()
            .enumerate()
            .filter(|(_, step)| !skip.contains(&step.task))
            .map(|(index, step)| {
                self.compose_step(project_name, flow, index, skip)
                    .with_context(|| format!("step {}", step.task))
            })
            .collect::<Result<_>>()?;
        ensure!(!steps.is_empty(), "every step is switched off");
        Ok(steps)
    }

    /// A live session on one file of a project. `loop_script` is the server's own script
    /// which waits for requests.
    pub fn compose_session(
        &self,
        project_name: &str,
        file: &Path,
        loop_script: PathBuf,
        live: Live,
    ) -> Result<Task> {
        let project = self
            .project(project_name)
            .with_context(|| format!("project {project_name}"))?;
        ensure!(
            file.components().next().is_some() && is_inside(file),
            "name the file relative to the project's root"
        );
        let path = project.root.join(file);
        ensure!(path.is_file(), "file not found: {}", path.display());
        let version = project.revit_version;
        let output = project.output.clone().unwrap_or_else(|| "_Output".into());
        let task = Task {
            name: format!("{project_name}: live session on {}", file.display()),
            files: FileSource::List(vec![path]),
            gather: false,
            scripts: vec![loop_script],
            python_path: self.libraries.get(&version).cloned().unwrap_or_default(),
            after: Vec::new(),
            open: OpenOptions::default(),
            revit_version: Some(version),
            timeouts: Timeouts::default(),
            on_failure: OnFailure::default(),
            instances: 1,
            instance_stagger_s: None,
            live: Some(live),
            context: Some(RunContext {
                project: project_name.to_string(),
                task: "session".to_string(),
                root: project.root.clone(),
                output: project.root.join(output).join("session"),
                library: self.library.clone(),
                values: project.values,
                chain: None,
                outputs: Default::default(),
            }),
        };
        task.validate()?;
        Ok(task)
    }

    /// The script of the library a request names, for a Revit version.
    pub fn library_script(&self, script: &Path, version: u16) -> Result<PathBuf> {
        self.script(script, version)
    }

    /// The steps of a chain on a project, without those in `skip`.
    pub fn compose_chain(
        &self,
        project_name: &str,
        chain_name: &str,
        skip: &[String],
    ) -> Result<Vec<Task>> {
        let project = self
            .project(project_name)
            .with_context(|| format!("project {project_name}"))?;
        ensure!(
            project.chains.iter().any(|c| c == chain_name),
            "the project does not list the chain {chain_name}"
        );
        let chain = self
            .chain(chain_name)
            .with_context(|| format!("chain {chain_name}"))?;
        for name in skip {
            ensure!(
                chain.tasks.contains(name),
                "the chain has no task {name} to skip"
            );
        }
        self.compose_flow(project_name, &chain.into(), skip)
    }

    /// The script for a Revit version: `folder/2027/name.py` if there is one, otherwise
    /// `folder/name.py`.
    fn script(&self, script: &Path, version: u16) -> Result<PathBuf> {
        ensure!(
            is_inside(script),
            "scripts are named relative to the library: {}",
            script.display()
        );
        let plain = self.library.join(script);
        let own = script
            .file_name()
            .map(|name| plain.with_file_name(version.to_string()).join(name));
        let chosen = own.filter(|p| p.is_file()).unwrap_or(plain);
        ensure!(chosen.is_file(), "script not found: {}", chosen.display());
        Ok(chosen)
    }

    /// The run of one task on one project, with everything checked which can be before Revit
    /// is started.
    pub fn compose(&self, project_name: &str, task_name: &str) -> Result<Task> {
        let project = self
            .project(project_name)
            .with_context(|| format!("project {project_name}"))?;
        ensure!(
            project.tasks.iter().any(|t| t == task_name),
            "the project does not list the task {task_name}"
        );
        self.compose_task(project_name, &project, task_name, &Default::default(), None)
    }

    fn compose_task(
        &self,
        project_name: &str,
        project: &Project,
        task_name: &str,
        set: &BTreeMap<String, String>,
        gathered: Option<&str>,
    ) -> Result<Task> {
        let template = self
            .template(task_name)
            .with_context(|| format!("task {task_name}"))?;
        let mut values = project.values.clone();
        values.extend(set.clone());
        for value in &template.needs_values {
            ensure!(
                values.contains_key(value),
                "the project has no value `{value}`"
            );
        }
        for (name, value) in &values {
            ensure!(
                !name.contains(['=', '\n', '\r']) && !value.contains(['\n', '\r']),
                "value `{name}` must be a single line"
            );
        }
        ensure!(
            project.root.is_dir(),
            "root folder not found: {}",
            project.root.display()
        );

        let version = project.revit_version;
        let in_root = |p: &PathBuf| project.root.join(p);
        let gather = template.provides_files.is_some();
        let files = if gather {
            ensure!(
                template.scripts.len() == 1 && template.after.is_empty(),
                "a gathering task has one script and no `after`"
            );
            FileSource::Script(self.script(&template.scripts[0], version)?)
        } else if let Some(from) = gathered {
            FileSource::Gathered(from.to_string())
        } else {
            let set = project.files.get(&template.uses_files).with_context(|| {
                format!("the project has no file set `{}`", template.uses_files)
            })?;
            match set {
                FileSet::List(files) => FileSource::List(files.iter().map(in_root).collect()),
                FileSet::Folder { path, recursive } => {
                    let path = in_root(path);
                    ensure!(path.is_dir(), "folder not found: {}", path.display());
                    FileSource::Folder {
                        path,
                        recursive: *recursive,
                    }
                }
                FileSet::Script(script) => FileSource::Script(self.script(script, version)?),
            }
        };
        let scripts = |list: &[PathBuf]| -> Result<Vec<PathBuf>> {
            list.iter().map(|s| self.script(s, version)).collect()
        };
        let output = project.output.clone().unwrap_or_else(|| "_Output".into());
        let task = Task {
            name: format!("{project_name}: {task_name}"),
            files,
            gather,
            scripts: if gather {
                Vec::new()
            } else {
                scripts(&template.scripts)?
            },
            python_path: self.libraries.get(&version).cloned().unwrap_or_default(),
            after: scripts(&template.after)?,
            open: template.open,
            revit_version: Some(version),
            timeouts: template.timeouts,
            on_failure: template.on_failure,
            instances: template.instances,
            instance_stagger_s: template.instance_stagger_s,
            live: None,
            context: Some(RunContext {
                project: project_name.to_string(),
                task: task_name.to_string(),
                root: project.root.clone(),
                output: in_root(&output).join(task_name),
                library: self.library.clone(),
                values,
                chain: None,
                outputs: Default::default(),
            }),
        };
        task.validate()?;
        Ok(task)
    }
}

/// Whether a relative path stays inside the folder it is joined to.
pub fn is_inside(path: &Path) -> bool {
    path.components()
        .all(|c| matches!(c, std::path::Component::Normal(_)))
}

fn load<T: serde::de::DeserializeOwned>(folder: &Path, name: &str) -> Result<T> {
    ensure!(
        is_inside(Path::new(name)) && Path::new(name).components().count() == 1,
        "not a name: {name}"
    );
    let path = folder.join(format!("{name}.json"));
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .with_context(|| format!("invalid file {}", path.display()))
}
