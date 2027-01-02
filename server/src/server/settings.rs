//! Reading and writing project files from the settings page.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::Arc;

use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use super::Server;
use crate::project::Project;

pub(super) type Failure = (StatusCode, String);

pub(super) fn bad(error: impl std::fmt::Display) -> Failure {
    (StatusCode::BAD_REQUEST, format!("{error:#}"))
}

pub(super) fn internal(error: impl std::fmt::Display) -> Failure {
    (StatusCode::INTERNAL_SERVER_ERROR, format!("{error:#}"))
}

/// A name which is safe as a file name. `what` begins the complaint.
pub(super) fn plain_name(what: &str, name: &str) -> Result<(), Failure> {
    let plain = !name.trim().is_empty()
        && name.len() <= 60
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_- ".contains(c));
    plain.then_some(()).ok_or_else(|| {
        bad(format!(
            "{what}'s name has letters, digits, spaces, `_` and `-`: {name}"
        ))
    })
}

#[derive(Serialize)]
struct Settings {
    project: Project,
    /// Send it back when saving, so that a change made meanwhile is not lost.
    revision: String,
    /// What stops the project's tasks and chains as it is.
    problems: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    project: Project,
    /// Absent for a new project.
    #[serde(default)]
    revision: Option<String>,
}

/// Which version of a file this is. `None` if there is no file.
pub(super) fn revision(path: &Path) -> Option<String> {
    let mut hasher = DefaultHasher::new();
    std::fs::read(path).ok()?.hash(&mut hasher);
    Some(format!("{:016x}", hasher.finish()))
}

impl Server {
    fn settings_of(&self, name: &str) -> Result<Settings, Failure> {
        let catalogue = self.catalogue()?;
        let path = catalogue.project_path(name).map_err(bad)?;
        let revision =
            revision(&path).ok_or((StatusCode::NOT_FOUND, "no such project".to_string()))?;
        let project = catalogue.project_as_written(name).map_err(bad)?;
        let problems = self.problems(name, &project);
        Ok(Settings {
            project,
            revision,
            problems,
        })
    }

    fn problems(&self, name: &str, project: &Project) -> Vec<String> {
        let Ok(catalogue) = self.catalogue() else {
            return Vec::new();
        };
        if let Err(error) = project.check() {
            return vec![format!("{error:#}")];
        }
        if !project.root.is_dir() {
            let root = project.root.display();
            return vec![format!("root folder not found: {root}")];
        }
        let tasks = project.tasks.iter().filter_map(|task| {
            let checked = catalogue
                .compose(name, task)
                .map_err(|e| format!("{e:#}"))
                .and_then(|composed| self.check(&composed));
            checked.err().map(|e| format!("task {task}: {e}"))
        });
        let chains = project.chains.iter().filter_map(|chain| {
            let checked = catalogue
                .compose_chain(name, chain, &[])
                .map_err(|e| format!("{e:#}"))
                .and_then(|steps| steps.iter().try_for_each(|task| self.check(task)));
            checked.err().map(|e| format!("chain {chain}: {e}"))
        });
        tasks.chain(chains).collect()
    }

    /// Writes the project's file, keeping the one before as `<name>.json.bak`. A project whose
    /// tasks cannot run yet is saved too, as it may take more than one go; they are reported.
    fn save_project(&self, name: &str, save: &Save) -> Result<Settings, Failure> {
        let catalogue = self.catalogue()?;
        let path = catalogue.project_path(name).map_err(bad)?;
        save.project.check().map_err(bad)?;
        let _one_at_a_time = self.saving.lock().unwrap();
        match (revision(&path), &save.revision) {
            (None, None) => plain_name("a project", name)?,
            (Some(now), Some(seen)) if &now == seen => {
                std::fs::copy(&path, path.with_extension("json.bak")).map_err(internal)?;
            }
            (Some(_), None) => {
                let taken = "there is such a project already".to_string();
                return Err((StatusCode::CONFLICT, taken));
            }
            _ => {
                let changed = "the project was changed since you opened it; load it again";
                return Err((StatusCode::CONFLICT, changed.to_string()));
            }
        }
        std::fs::create_dir_all(&catalogue.projects).map_err(internal)?;
        let json = serde_json::to_vec_pretty(&save.project).map_err(internal)?;
        // In one step, so that a run never reads half a file.
        let draft = path.with_extension("json.new");
        std::fs::write(&draft, json).map_err(internal)?;
        std::fs::rename(&draft, &path).map_err(internal)?;
        self.settings_of(name)
    }
}

pub(super) fn answer<T: Serialize>(result: Result<T, Failure>) -> Response {
    match result {
        Ok(value) => Json(value).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn read(State(server): State<Arc<Server>>, UrlPath(name): UrlPath<String>) -> Response {
    answer(server.settings_of(&name))
}

async fn save(
    State(server): State<Arc<Server>>,
    UrlPath(name): UrlPath<String>,
    Json(wanted): Json<Save>,
) -> Response {
    answer(server.save_project(&name, &wanted))
}

/// The library's scripts, to choose a file list script from.
async fn scripts(State(server): State<Arc<Server>>) -> Response {
    answer(server.catalogue().map(|c| c.library_scripts()))
}

pub(super) fn routes() -> Router<Arc<Server>> {
    Router::new()
        .route("/projects/{project}/settings", get(read).put(save))
        .route("/library/scripts", get(scripts))
}
