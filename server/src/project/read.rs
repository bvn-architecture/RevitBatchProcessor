//! Reading the project, task, chain and flow files.

use std::path::Path;

use anyhow::{ensure, Context as _, Result};

use super::{is_inside, Catalogue, Chain, Flow, Project, Template, OLDEST_REVIT};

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
