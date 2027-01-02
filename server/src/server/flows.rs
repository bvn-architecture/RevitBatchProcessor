//! Flows put together on the web page from task blocks: saving, checking and running them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::extract::{Path as UrlPath, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::settings::plain_name;
use super::Server;
use crate::project::{Flow, Setting, Skip, Step};
use crate::provider;
use crate::task::{FileSource, Task, Worksets};

/// The most file names a check returns for a step.
/// As many file names as a check gives: enough to read through before agreeing to a run.
const PREVIEW: usize = 500;

type Failure = (StatusCode, String);

fn bad(error: impl std::fmt::Display) -> Failure {
    (StatusCode::BAD_REQUEST, format!("{error:#}"))
}

fn internal(error: impl std::fmt::Display) -> Failure {
    (StatusCode::INTERNAL_SERVER_ERROR, format!("{error:#}"))
}

/// A task as the builder shows it.
#[derive(Serialize)]
struct Block {
    name: String,
    error: Option<String>,
    title: Option<String>,
    description: Option<String>,
    uses_files: Option<String>,
    needs_values: Vec<String>,
    needs_output_of: Vec<String>,
    provides_files: Option<String>,
    /// `null` for a task which cannot be read.
    runs: Option<Runs>,
    /// Made on the web page, so it can be changed there.
    made: bool,
    changes_models: bool,
    settings: Vec<Setting>,
    instances: u32,
    instance_stagger_s: Option<u64>,
    per_file_s: u64,
    worksets: Worksets,
}

/// Where a task's scripts run. A project may also pick a block's files with a script, which
/// is not the block's doing and not counted.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Runs {
    Revit,
    /// A gathering task.
    Outside,
    /// In Revit, then the `after` scripts outside it.
    Both,
}

#[derive(Serialize)]
struct FlowView {
    name: String,
    /// Saved on the page, so it can be changed there; the library's chains cannot.
    saved: bool,
    error: Option<String>,
    steps: Vec<Step>,
}

#[derive(Serialize)]
struct StepCheck {
    task: String,
    changes_models: bool,
    /// Why the flow cannot run.
    problems: Vec<String>,
    files: Option<String>,
    /// Their names, where they are known before running.
    preview: Vec<PathBuf>,
}

pub(super) fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
        .collect();
    names.sort();
    names
}

impl Server {
    fn blocks(&self) -> Result<Vec<Block>, Failure> {
        let catalogue = self.catalogue()?;
        let block = |name: String| {
            let loaded = catalogue.template(&name);
            let error = loaded.as_ref().err().map(|e| format!("{e:#}"));
            let t = loaded.ok();
            Block {
                made: catalogue.made_block(&name).is_some(),
                changes_models: t.as_ref().is_some_and(|t| t.changes_models),
                error,
                title: t.as_ref().and_then(|t| t.title.clone()),
                description: t.as_ref().and_then(|t| t.description.clone()),
                uses_files: t.as_ref().map(|t| t.uses_files.clone()),
                needs_values: t.as_ref().map_or_else(Vec::new, |t| t.needs_values.clone()),
                needs_output_of: t
                    .as_ref()
                    .map_or_else(Vec::new, |t| t.needs_output_of.clone()),
                provides_files: t.as_ref().and_then(|t| t.provides_files.clone()),
                runs: t.as_ref().map(|t| {
                    if t.provides_files.is_some() {
                        Runs::Outside
                    } else if t.before.is_empty() && t.after.is_empty() {
                        Runs::Revit
                    } else {
                        Runs::Both
                    }
                }),
                settings: t.as_ref().map_or_else(Vec::new, |t| t.settings.clone()),
                instances: t.as_ref().map_or(1, |t| t.instances),
                instance_stagger_s: t.as_ref().and_then(|t| t.instance_stagger_s),
                per_file_s: t.as_ref().map_or(0, |t| t.timeouts.per_file_s),
                worksets: t.map_or_else(Default::default, |t| t.open.worksets),
                name,
            }
        };
        let mut names = names_in(&catalogue.tasks);
        names.extend(catalogue.made_block_names());
        names.sort();
        names.dedup();
        Ok(names.into_iter().map(block).collect())
    }

    /// The flow of this name: one saved on the page, else a chain of the library.
    fn flow(&self, name: &str) -> Result<(Flow, bool), Failure> {
        plain_name("a flow", name)?;
        let catalogue = self.catalogue()?;
        if catalogue.flows.join(format!("{name}.json")).is_file() {
            return Ok((catalogue.flow(name).map_err(bad)?, true));
        }
        let chain = catalogue
            .chain(name)
            .map_err(|e| (StatusCode::NOT_FOUND, format!("{e:#}")))?;
        Ok((chain.into(), false))
    }

    fn flows(&self) -> Result<Vec<FlowView>, Failure> {
        let catalogue = self.catalogue()?;
        let mut names = names_in(&catalogue.flows);
        names.extend(names_in(&catalogue.chains));
        names.sort();
        names.dedup();
        let view = |name: String| match self.flow(&name) {
            Ok((flow, saved)) => FlowView {
                name,
                saved,
                error: None,
                steps: flow.steps,
            },
            Err((_, error)) => FlowView {
                saved: catalogue.flows.join(format!("{name}.json")).is_file(),
                name,
                error: Some(error),
                steps: Vec::new(),
            },
        };
        Ok(names.into_iter().map(view).collect())
    }

    fn save_flow(&self, name: &str, flow: &Flow) -> Result<(), Failure> {
        plain_name("a flow", name)?;
        let catalogue = self.catalogue()?;
        if catalogue.chains.join(format!("{name}.json")).is_file() {
            return Err((
                StatusCode::CONFLICT,
                format!("the script library has a chain called {name}; use another name"),
            ));
        }
        flow.check().map_err(bad)?;
        for step in &flow.steps {
            catalogue.template(&step.task).map_err(bad)?;
        }
        std::fs::create_dir_all(&catalogue.flows).map_err(internal)?;
        let file = catalogue.flows.join(format!("{name}.json"));
        let json = serde_json::to_vec_pretty(flow).map_err(internal)?;
        std::fs::write(file, json).map_err(internal)
    }

    fn delete_flow(&self, name: &str) -> Result<(), Failure> {
        plain_name("a flow", name)?;
        let file = self.catalogue()?.flows.join(format!("{name}.json"));
        std::fs::remove_file(file)
            .map_err(|_| (StatusCode::NOT_FOUND, "no saved flow of that name".into()))
    }

    /// What would stop the flow on this project, step by step, without opening Revit.
    async fn check_flow(&self, project: &str, flow: &Flow) -> Result<Vec<StepCheck>, Failure> {
        flow.check().map_err(bad)?;
        let catalogue = self.catalogue()?;
        catalogue.project(project).map_err(bad)?;
        let order: Vec<&str> = flow.steps.iter().map(|s| s.task.as_str()).collect();
        let mut checks = Vec::new();
        for (index, step) in flow.steps.iter().enumerate() {
            let mut check = StepCheck {
                task: step.task.clone(),
                changes_models: catalogue
                    .template(&step.task)
                    .is_ok_and(|t| t.changes_models),
                problems: Vec::new(),
                files: None,
                preview: Vec::new(),
            };
            let task = match catalogue.compose_step(project, flow, index, &Default::default()) {
                Ok(task) => task,
                Err(error) => {
                    // a gathering step placed too late explains a missing file set
                    let uses = catalogue.template(&step.task).map(|t| t.uses_files);
                    let late = order[index + 1..].iter().find(|later| {
                        catalogue.template(later).is_ok_and(|t| {
                            t.provides_files.is_some()
                                && t.provides_files.as_ref() == uses.as_ref().ok()
                        })
                    });
                    if let Some(late) = late {
                        check.problems.push(format!("put {late} before this step"));
                    }
                    check.problems.push(format!("{error:#}"));
                    checks.push(check);
                    continue;
                }
            };
            if let Err(error) = self.check(&task) {
                check.problems.push(error);
            }
            let needed = catalogue
                .template(&step.task)
                .map(|t| t.needs_output_of)
                .unwrap_or_default();
            for other in needed {
                match order.iter().position(|t| *t == other) {
                    Some(at) if at < index => {}
                    Some(_) => check.problems.push(format!("put {other} before this step")),
                    // left out of the flow: an earlier successful run will do
                    None => {
                        let ran = task
                            .context
                            .as_ref()
                            .is_some_and(|c| self.outputs(c).contains_key(&other));
                        if !ran {
                            check.problems.push(format!(
                                "needs the output of {other}: add it before this step, or run it first"
                            ));
                        }
                    }
                }
            }
            self.preview(&task, &mut check).await;
            if let FileSource::Gathered(from) = &task.files {
                if catalogue.template(from).is_ok_and(|t| t.cloud_models) {
                    check.files = Some(
                        "from a list gathered by an earlier step; cloud models in it are opened live, not detached"
                            .into(),
                    );
                }
            }
            checks.push(check);
        }
        Ok(checks)
    }

    async fn preview(&self, task: &Task, check: &mut StepCheck) {
        if let FileSource::Gathered(_) = &task.files {
            check.files = Some("gathered by an earlier step when the flow runs".to_string());
            return;
        }
        if let FileSource::Script(_) = &task.files {
            check.files = Some("chosen by a script when the step runs".to_string());
            return;
        }
        match provider::resolve(&task.files, &self.settings.data_folder).await {
            Ok(files) => {
                let missing = files
                    .iter()
                    .filter(|f| !f.is_file() && !crate::cloud::is_cloud(f))
                    .count();
                if missing > 0 {
                    check.problems.push(match missing {
                        1 => "1 file does not exist".to_string(),
                        _ => format!("{missing} files do not exist"),
                    });
                }
                let plural = if files.len() == 1 { "" } else { "s" };
                check.files = Some(format!("{} file{plural}", files.len()));
                check.preview = files.into_iter().take(PREVIEW).collect();
            }
            Err(error) => check.problems.push(format!("{error:#}")),
        }
    }

    fn run_flow(&self, project: &str, name: &str, skip: &[Skip]) -> Result<Vec<String>, Failure> {
        let (flow, _) = self.flow(name)?;
        let steps = self
            .catalogue()?
            .compose_flow(project, &flow, skip)
            .map_err(bad)?;
        self.submit_all(steps, Some(name))
    }
}

fn answer<T: Serialize>(result: Result<T, Failure>) -> Response {
    match result {
        Ok(value) => Json(value).into_response(),
        Err(error) => error.into_response(),
    }
}

fn done(result: Result<(), Failure>) -> Response {
    match result {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(error) => error.into_response(),
    }
}

async fn blocks(State(server): State<Arc<Server>>) -> Response {
    answer(server.blocks())
}

async fn flows(State(server): State<Arc<Server>>) -> Response {
    answer(server.flows())
}

async fn save(
    State(server): State<Arc<Server>>,
    UrlPath(name): UrlPath<String>,
    Json(flow): Json<Flow>,
) -> Response {
    done(server.save_flow(&name, &flow))
}

async fn delete(State(server): State<Arc<Server>>, UrlPath(name): UrlPath<String>) -> Response {
    done(server.delete_flow(&name))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Check {
    project: String,
    steps: Vec<Step>,
}

async fn check(State(server): State<Arc<Server>>, Json(body): Json<Check>) -> Response {
    let flow = Flow { steps: body.steps };
    answer(server.check_flow(&body.project, &flow).await)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RunBody {
    #[serde(default)]
    skip: Vec<Skip>,
}

async fn run(
    State(server): State<Arc<Server>>,
    UrlPath((project, name)): UrlPath<(String, String)>,
    Json(body): Json<RunBody>,
) -> Response {
    match server.run_flow(&project, &name, &body.skip) {
        Ok(ids) => (
            StatusCode::CREATED,
            Json(json!({ "id": ids[0], "ids": ids })),
        )
            .into_response(),
        Err(error) => error.into_response(),
    }
}

pub(super) fn routes() -> Router<Arc<Server>> {
    Router::new()
        .route("/blocks", get(blocks))
        .route("/flows", get(flows))
        .route("/flows/{name}", put(save).delete(delete))
        .route("/flow-check", post(check))
        .route("/projects/{project}/flows/{name}/run", post(run))
}
