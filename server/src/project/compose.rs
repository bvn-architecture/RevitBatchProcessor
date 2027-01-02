//! Joining a project and a task, chain or flow into the [`Task`]s the runner carries out, with
//! everything checked which can be before Revit is started.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context as _, Result};

use super::{is_inside, Catalogue, FileSet, Flow, Project, Skip, BLOCK_SCRIPTS};
use crate::task::{FileSource, Live, OnFailure, OpenOptions, RunContext, Task, Timeouts};

impl Catalogue {
    /// The earlier step of a flow which gathers the files `flow.steps[index]` uses.
    pub fn gatherer<'a>(
        &self,
        flow: &'a Flow,
        index: usize,
        skip: &BTreeSet<usize>,
    ) -> Option<&'a str> {
        let uses = self.template(&flow.steps.get(index)?.task).ok()?.uses_files;
        flow.steps[..index]
            .iter()
            .enumerate()
            .rev()
            .filter(|(place, _)| !skip.contains(place))
            .map(|(_, step)| step)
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
        skip: &BTreeSet<usize>,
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
        skip: &[Skip],
    ) -> Result<Vec<Task>> {
        flow.check()?;
        let skip = &flow.skipped(skip)?;
        let steps: Vec<Task> = flow
            .steps
            .iter()
            .enumerate()
            .filter(|(place, _)| !skip.contains(place))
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
            before: Vec::new(),
            after: Vec::new(),
            after_always: false,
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
                block: None,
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
        skip: &[Skip],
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
        self.compose_flow(project_name, &chain.into(), skip)
    }

    fn script(&self, script: &Path, version: u16) -> Result<PathBuf> {
        script_in(&self.library, script, version)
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
        // a block made on the web page brings its own scripts
        let block = self.made_block(task_name);
        let own = |script: &PathBuf| -> Result<PathBuf> {
            match &block {
                Some(folder) => script_in(folder, script, version),
                None => self.script(script, version),
            }
        };
        // a cloud model is not a path
        let in_root = |p: &PathBuf| match crate::cloud::is_cloud(p) {
            true => p.clone(),
            false => project.root.join(p),
        };
        let gather = template.provides_files.is_some();
        let files = if gather {
            ensure!(
                template.scripts.len() == 1
                    && template.before.is_empty()
                    && template.after.is_empty(),
                "a gathering task has one script, and no `before` or `after`"
            );
            FileSource::Script(own(&template.scripts[0])?)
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
        let scripts =
            |list: &[PathBuf]| -> Result<Vec<PathBuf>> { list.iter().map(&own).collect() };
        let mut python_path = self.libraries.get(&version).cloned().unwrap_or_default();
        python_path.extend(block.iter().map(|folder| folder.join(BLOCK_SCRIPTS)));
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
            python_path,
            before: scripts(&template.before)?,
            after: scripts(&template.after)?,
            after_always: template.after_always,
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
                block: block.clone(),
                values,
                chain: None,
                outputs: Default::default(),
            }),
        };
        task.validate()?;
        Ok(task)
    }
}

/// The script for a Revit version: `folder/2027/name.py` if there is one, otherwise
/// `folder/name.py`.
fn script_in(root: &Path, script: &Path, version: u16) -> Result<PathBuf> {
    ensure!(
        is_inside(script),
        "scripts are named relative to the library: {}",
        script.display()
    );
    let plain = root.join(script);
    let own = script
        .file_name()
        .map(|name| plain.with_file_name(version.to_string()).join(name));
    let chosen = own.filter(|p| p.is_file()).unwrap_or(plain);
    ensure!(chosen.is_file(), "script not found: {}", chosen.display());
    Ok(chosen)
}
