//! Blocks made on the web page from scripts sent to a project, usually once they have worked
//! in a live session. They are kept beside the flows, not in the script library, whose git
//! checkout is left to be updated.
//!
//! A block is a folder: `block.json` is its task, `source.json` says where its scripts came
//! from, and `block/` is a copy of them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use super::session::script_name;
use super::settings::{answer, bad, internal, plain_name, revision, Failure};
use super::Server;
use crate::project::{Catalogue, Template, BLOCK_FILE, BLOCK_SCRIPTS};
use crate::report::RunState;

const SOURCE_FILE: &str = "source.json";

/// Which scripts of a project a block was made from.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Source {
    project: String,
    /// The one which does the work, as it was sent, e.g. `checks/walls.py`.
    script: String,
    /// Run outside Revit before anything else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before: Option<String>,
    /// Run outside Revit once the files are done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<String>,
}

#[derive(Serialize)]
struct Definition {
    /// Its `scripts`, `before` and `after` are set by the server from the source.
    task: Template,
    source: Option<Source>,
    revision: String,
    /// The flows and projects which use it.
    used_by: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Save {
    task: Template,
    /// Copies the scripts anew. Needed for a new block; without it they stay as they are.
    #[serde(default)]
    source: Option<Source>,
    /// Absent for a new block.
    #[serde(default)]
    revision: Option<String>,
}

fn copy_scripts(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            if entry.file_name() != "__pycache__" {
                copy_scripts(&entry.path(), &target)?;
            }
        } else if entry.path().extension().is_some_and(|e| e == "py") {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn source_of(folder: &Path) -> Option<Source> {
    let text = std::fs::read(folder.join(SOURCE_FILE)).ok()?;
    serde_json::from_slice(&text).ok()
}

/// What a task must have to be run, as far as can be told without a project.
fn check(task: &Template) -> Result<(), Failure> {
    let gather = task.provides_files.as_deref();
    if gather.is_some_and(|set| set.trim().is_empty()) {
        return Err(bad("name the file set it gathers"));
    }
    if gather.is_none() && task.uses_files.trim().is_empty() {
        return Err(bad("name the file set it works on"));
    }
    if task.instances == 0 || task.timeouts.per_file_s == 0 {
        return Err(bad("instances and the time per file must be above 0"));
    }
    let names = task.settings.iter().map(|s| &s.name);
    for value in names.chain(&task.needs_values) {
        if value.trim().is_empty() || value.contains(['=', '\n', '\r']) {
            return Err(bad(format!("not a value's name: {value:?}")));
        }
    }
    Ok(())
}

impl Server {
    /// The names of the flows and projects which run the task.
    fn used_by(&self, catalogue: &Catalogue, task: &str) -> Vec<String> {
        let mut used = Vec::new();
        for name in super::flows::names_in(&catalogue.flows) {
            let flow = catalogue.flow(&name);
            if flow.is_ok_and(|f| f.steps.iter().any(|s| s.task == task)) {
                used.push(format!("flow {name}"));
            }
        }
        for name in catalogue.project_names().unwrap_or_default() {
            let project = catalogue.project_as_written(&name);
            if project.is_ok_and(|p| p.tasks.iter().any(|t| t == task)) {
                used.push(format!("project {name}"));
            }
        }
        used
    }

    /// The folder of the block, for a name which can be one.
    fn block_folder<'a>(&'a self, name: &str) -> Result<(&'a Catalogue, PathBuf), Failure> {
        plain_name("a block", name)?;
        let catalogue = self.catalogue()?;
        Ok((catalogue, catalogue.blocks.join(name)))
    }

    fn definition(&self, name: &str) -> Result<Definition, Failure> {
        let (catalogue, folder) = self.block_folder(name)?;
        let file = folder.join(BLOCK_FILE);
        let revision = revision(&file).ok_or((
            StatusCode::NOT_FOUND,
            "no block of that name was made here".to_string(),
        ))?;
        Ok(Definition {
            task: catalogue.template(name).map_err(bad)?,
            source: source_of(&folder),
            revision,
            used_by: self.used_by(catalogue, name),
        })
    }

    fn save_block(&self, name: &str, save: &Save) -> Result<Definition, Failure> {
        let (catalogue, folder) = self.block_folder(name)?;
        if catalogue.tasks.join(format!("{name}.json")).is_file() {
            return Err((
                StatusCode::CONFLICT,
                format!("the script library has a task called {name}; use another name"),
            ));
        }
        check(&save.task)?;
        let _one_at_a_time = self.saving.lock().unwrap();
        let file = folder.join(BLOCK_FILE);
        match (revision(&file), &save.revision) {
            (None, None) if save.source.is_some() => {}
            (None, None) => return Err(bad("choose the script it runs")),
            (Some(now), Some(seen)) if &now == seen => {}
            (Some(_), None) => {
                let taken = "there is such a block already".to_string();
                return Err((StatusCode::CONFLICT, taken));
            }
            _ => {
                let changed = "the block was changed since you opened it; load it again";
                return Err((StatusCode::CONFLICT, changed.to_string()));
            }
        }

        let mut task = save.task.clone();
        match &save.source {
            Some(source) => {
                let sent = self.scripts_folder(&source.project)?;
                let inside = |script: &str| -> Result<PathBuf, Failure> {
                    let relative = script_name(script)?;
                    if !sent.join(&relative).is_file() {
                        let missing = format!("{} has no script {script}", source.project);
                        return Err((StatusCode::NOT_FOUND, missing));
                    }
                    Ok(Path::new(BLOCK_SCRIPTS).join(relative))
                };
                task.scripts = vec![inside(&source.script)?];
                let optional = |script: &Option<String>| -> Result<Vec<PathBuf>, Failure> {
                    script.iter().map(|script| inside(script)).collect()
                };
                task.before = optional(&source.before)?;
                task.after = optional(&source.after)?;
                if task.provides_files.is_some()
                    && !(task.before.is_empty() && task.after.is_empty())
                {
                    return Err(bad(
                        "a gathering block has no script to run before or afterwards",
                    ));
                }
                // beside the old copy first, so that a fault leaves the block as it was
                let fresh = folder.join("copying");
                let _ = std::fs::remove_dir_all(&fresh);
                copy_scripts(&sent, &fresh).map_err(internal)?;
                let old = folder.join(BLOCK_SCRIPTS);
                if old.exists() {
                    std::fs::remove_dir_all(&old).map_err(internal)?;
                }
                std::fs::rename(&fresh, &old).map_err(internal)?;
                let json = serde_json::to_vec_pretty(source).map_err(internal)?;
                std::fs::write(folder.join(SOURCE_FILE), json).map_err(internal)?;
            }
            None => {
                let kept = catalogue.template(name).map_err(bad)?;
                task.scripts = kept.scripts;
                task.before = kept.before;
                task.after = kept.after;
            }
        }
        let json = serde_json::to_vec_pretty(&task).map_err(internal)?;
        // In one step, so that a run never reads half a file.
        let draft = file.with_extension("json.new");
        std::fs::write(&draft, json).map_err(internal)?;
        std::fs::rename(&draft, &file).map_err(internal)?;
        self.definition(name)
    }

    fn delete_block(&self, name: &str) -> Result<(), Failure> {
        let (catalogue, folder) = self.block_folder(name)?;
        if !folder.join(BLOCK_FILE).is_file() {
            return Err((
                StatusCode::NOT_FOUND,
                "no block of that name was made here".to_string(),
            ));
        }
        let used = self.used_by(catalogue, name);
        if !used.is_empty() {
            let used = used.join(", ");
            return Err((StatusCode::CONFLICT, format!("it is used by {used}")));
        }
        let waiting = self.runs.lock().unwrap().values().any(|e| {
            matches!(e.report.state, RunState::Queued | RunState::Running)
                && e.task.scripts.iter().any(|s| s.starts_with(&folder))
        });
        if waiting {
            let busy = "a run which uses it is queued or running".to_string();
            return Err((StatusCode::CONFLICT, busy));
        }
        std::fs::remove_dir_all(&folder).map_err(internal)
    }
}

async fn read(State(server): State<Arc<Server>>, UrlPath(name): UrlPath<String>) -> Response {
    answer(server.definition(&name))
}

async fn save(
    State(server): State<Arc<Server>>,
    UrlPath(name): UrlPath<String>,
    Json(wanted): Json<Save>,
) -> Response {
    answer(server.save_block(&name, &wanted))
}

async fn delete(State(server): State<Arc<Server>>, UrlPath(name): UrlPath<String>) -> Response {
    match server.delete_block(&name) {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => error.into_response(),
    }
}

pub(super) fn routes() -> Router<Arc<Server>> {
    Router::new()
        .route("/blocks/{name}", put(save).delete(delete))
        .route("/blocks/{name}/definition", get(read))
}
