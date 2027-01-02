//! The projects as the front end lists them, and running their tasks and chains by name.

use std::path::PathBuf;

use axum::http::StatusCode;
use serde::Serialize;

use super::Server;
use crate::project::{Catalogue, Skip};
use crate::task::FileSource;

#[derive(Serialize)]
pub(super) struct ProjectView {
    name: String,
    error: Option<String>,
    revit_version: Option<u16>,
    root: Option<PathBuf>,
    tasks: Vec<TaskView>,
    chains: Vec<ChainView>,
}

#[derive(Serialize)]
struct ChainView {
    name: String,
    error: Option<String>,
    /// The names of its steps.
    tasks: Vec<String>,
}

#[derive(Serialize)]
struct TaskView {
    name: String,
    title: Option<String>,
    error: Option<String>,
    files: Option<String>,
    scripts: Vec<String>,
}

impl Server {
    pub(super) fn catalogue(&self) -> Result<&Catalogue, (StatusCode, String)> {
        self.settings.catalogue.as_ref().ok_or((
            StatusCode::NOT_FOUND,
            "the server has no projects".to_string(),
        ))
    }

    /// Every project and its tasks, as the files are now. Mistakes are listed, not hidden.
    pub(super) fn projects(&self) -> Result<Vec<ProjectView>, (StatusCode, String)> {
        let catalogue = self.catalogue()?;
        let names = catalogue
            .project_names()
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")))?;
        let view = |name: String| match catalogue.project(&name) {
            Err(error) => ProjectView {
                error: Some(format!("{error:#}")),
                name,
                revit_version: None,
                root: None,
                tasks: Vec::new(),
                chains: Vec::new(),
            },
            Ok(project) => ProjectView {
                error: None,
                revit_version: Some(project.revit_version),
                root: Some(project.root),
                tasks: project
                    .tasks
                    .iter()
                    .map(|task| self.task_view(catalogue, &name, task))
                    .collect(),
                chains: project
                    .chains
                    .iter()
                    .map(|chain| self.chain_view(catalogue, &name, chain))
                    .collect(),
                name,
            },
        };
        Ok(names.into_iter().map(view).collect())
    }

    fn chain_view(&self, catalogue: &Catalogue, project: &str, name: &str) -> ChainView {
        let checked = catalogue
            .compose_chain(project, name, &[])
            .map_err(|e| format!("{e:#}"))
            .and_then(|steps| steps.iter().try_for_each(|task| self.check(task)));
        ChainView {
            name: name.to_string(),
            error: checked.err(),
            tasks: catalogue.chain(name).map(|c| c.tasks).unwrap_or_default(),
        }
    }

    pub(super) fn run_chain(
        &self,
        project: &str,
        chain: &str,
        skip: &[Skip],
    ) -> Result<Vec<String>, (StatusCode, String)> {
        let steps = self
            .catalogue()?
            .compose_chain(project, chain, skip)
            .map_err(|e| (StatusCode::BAD_REQUEST, format!("{e:#}")))?;
        self.submit_all(steps, Some(chain))
    }

    fn task_view(&self, catalogue: &Catalogue, project: &str, name: &str) -> TaskView {
        let composed = catalogue
            .compose(project, name)
            .map_err(|e| format!("{e:#}"))
            .and_then(|task| self.check(&task).map(|()| task));
        let file_name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into();
        let title = catalogue.template(name).ok().and_then(|t| t.title);
        match composed {
            Err(error) => TaskView {
                name: name.to_string(),
                title,
                error: Some(error),
                files: None,
                scripts: Vec::new(),
            },
            Ok(task) => TaskView {
                name: name.to_string(),
                title,
                error: None,
                files: Some(match &task.files {
                    FileSource::List(files) => format!("{} listed files", files.len()),
                    FileSource::Folder { path, .. } => format!("files in {}", path.display()),
                    FileSource::Script(_) => "chosen by a script".to_string(),
                    FileSource::Command { program, .. } => format!("listed by {program}"),
                    FileSource::Gathered(_) => "gathered by an earlier step".to_string(),
                }),
                scripts: task
                    .scripts
                    .iter()
                    .chain(&task.before)
                    .chain(&task.after)
                    .map(file_name)
                    .collect(),
            },
        }
    }

    pub(super) fn run_task(
        &self,
        project: &str,
        task: &str,
    ) -> Result<String, (StatusCode, String)> {
        let task = self
            .catalogue()?
            .compose(project, task)
            .map_err(|e| (StatusCode::BAD_REQUEST, format!("{e:#}")))?;
        self.submit(task)
    }
}
