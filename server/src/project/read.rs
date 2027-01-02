//! Reading the project, task, chain and flow files.

use std::path::{Path, PathBuf};

use anyhow::{ensure, Context as _, Result};

use super::{is_inside, Catalogue, Chain, Flow, Project, Template, BLOCK_FILE, OLDEST_REVIT};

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
        project.check()?;
        Ok(project)
    }

    /// The project's file as it is, which may have mistakes to be put right.
    pub fn project_as_written(&self, name: &str) -> Result<Project> {
        load(&self.projects, name)
    }

    /// Where a project is kept, for a name which is a single file name.
    pub fn project_path(&self, name: &str) -> Result<PathBuf> {
        file_of(&self.projects, name)
    }

    /// The scripts of the library, relative to it and with `/`, sorted.
    pub fn library_scripts(&self) -> Vec<String> {
        let mut scripts = Vec::new();
        python_files(&self.library, "", &mut scripts);
        scripts.sort();
        scripts
    }

    /// A task of the library, or else a block made on the web page.
    pub fn template(&self, name: &str) -> Result<Template> {
        match self.made_block(name) {
            Some(folder) => read_json(&folder.join(BLOCK_FILE)),
            None => load(&self.tasks, name),
        }
    }

    /// The folder of a block made on the web page, unless the library has a task of the name.
    pub fn made_block(&self, name: &str) -> Option<PathBuf> {
        let library = file_of(&self.tasks, name).ok()?;
        let folder = self.blocks.join(name);
        (!library.is_file() && folder.join(BLOCK_FILE).is_file()).then_some(folder)
    }

    /// The names of the blocks made on the web page.
    pub fn made_block_names(&self) -> Vec<String> {
        let entries = std::fs::read_dir(&self.blocks).into_iter().flatten();
        entries
            .flatten()
            .filter(|e| e.path().join(BLOCK_FILE).is_file())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect()
    }

    pub fn chain(&self, name: &str) -> Result<Chain> {
        let chain: Chain = load(&self.chains, name)?;
        ensure!(!chain.tasks.is_empty(), "the chain has no tasks");
        Ok(chain)
    }

    pub fn flow(&self, name: &str) -> Result<Flow> {
        let flow: Flow = load(&self.flows, name)?;
        flow.check()?;
        Ok(flow)
    }
}

impl Project {
    /// What must hold whatever else is wrong.
    pub fn check(&self) -> Result<()> {
        ensure!(
            self.revit_version >= OLDEST_REVIT,
            "revit_version must be {OLDEST_REVIT} or later"
        );
        ensure!(
            self.root.is_absolute(),
            "root must be a full path: {}",
            self.root.display()
        );
        Ok(())
    }
}

fn python_files(folder: &Path, under: &str, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        // not `.git`, nor the folders which describe tasks, chains and examples
        if name.starts_with(['.', '_']) {
            continue;
        }
        if entry.path().is_dir() {
            python_files(&entry.path(), &format!("{under}{name}/"), found);
        } else if name.ends_with(".py") {
            found.push(format!("{under}{name}"));
        }
    }
}

fn file_of(folder: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        is_inside(Path::new(name)) && Path::new(name).components().count() == 1,
        "not a name: {name}"
    );
    Ok(folder.join(format!("{name}.json")))
}

fn load<T: serde::de::DeserializeOwned>(folder: &Path, name: &str) -> Result<T> {
    read_json(&file_of(folder, name)?)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .with_context(|| format!("invalid file {}", path.display()))
}
