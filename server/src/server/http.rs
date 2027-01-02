//! The routes, who may use them, and the front end's files.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::{ConnectInfo, Path as UrlPath, Query, Request, State};
use axum::http::{header, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use super::views::Filter;
use super::{about, blocks, console, flows, session, settings, Server};
use crate::host;
use crate::network;
use crate::project::Skip;
use crate::task::Task;

// The front end, built from `src-js/` by `npm run build` and committed.
const PAGE: &str = include_str!("../../web/index.html");
const APP_JS: &str = include_str!("../../web/app.js");
const APP_CSS: &str = include_str!("../../web/app.css");

/// The front end is public, as it holds no data. Everything under `/api` needs the token.
pub fn router(server: Arc<Server>) -> Router {
    let api = Router::new()
        .route("/projects", get(projects))
        .route("/projects/{project}/tasks/{task}/run", post(run_task))
        .route("/projects/{project}/chains/{chain}/run", post(run_chain))
        .route("/runs/{id}/again", post(again))
        .route("/status", get(status))
        .route("/host", get(host))
        .route("/tasks", post(submit))
        .route("/runs/{id}", get(run))
        .route("/runs/{id}/cancel", post(cancel))
        .merge(console::routes())
        .merge(session::routes())
        .merge(flows::routes())
        .merge(settings::routes())
        .merge(blocks::routes())
        .merge(about::routes())
        .route_layer(middleware::from_fn_with_state(server.clone(), authorise));
    Router::new()
        .route("/", get(page))
        .route("/flows", get(page))
        .route("/settings", get(page))
        .route("/blocks", get(page))
        .route("/help", get(page))
        .route("/app.js", get(app_js))
        .route("/app.css", get(app_css))
        .nest("/api", api)
        .layer(middleware::from_fn_with_state(server.clone(), local_only))
        .with_state(server)
}

/// Turns away anything from outside the local network. With open viewing it also checks the
/// name the server was reached by, so that a web site cannot read it through a visitor's
/// browser by pointing its own name here.
async fn local_only(State(server): State<Arc<Server>>, request: Request, next: Next) -> Response {
    let peer = request.extensions().get::<ConnectInfo<SocketAddr>>();
    if peer.is_some_and(|ConnectInfo(address)| !network::is_local(address.ip())) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if server.settings.open_view {
        let host = request
            .headers()
            .get(header::HOST)
            .and_then(|v| v.to_str().ok());
        if host.is_some_and(|host| !network::is_own_name(host, &server.settings.hosts)) {
            return (StatusCode::FORBIDDEN, "unknown host name").into_response();
        }
    }
    next.run(request).await
}

async fn authorise(State(server): State<Arc<Server>>, request: Request, next: Next) -> Response {
    // Sent scripts are code for this machine, so even reading them takes the token.
    let public = server.settings.open_view && !request.uri().path().contains("/scripts");
    if public && matches!(*request.method(), Method::GET | Method::HEAD) {
        return next.run(request).await;
    }
    let given = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if given == Some(server.settings.token.as_str()) {
        next.run(request).await
    } else {
        StatusCode::UNAUTHORIZED.into_response()
    }
}

async fn page() -> impl IntoResponse {
    // nothing inline and nothing from elsewhere
    let policy = "default-src 'self'";
    ([(header::CONTENT_SECURITY_POLICY, policy)], Html(PAGE))
}

async fn app_js() -> impl IntoResponse {
    let kind = "text/javascript; charset=utf-8";
    ([(header::CONTENT_TYPE, kind)], APP_JS)
}

async fn app_css() -> impl IntoResponse {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], APP_CSS)
}

async fn status(State(server): State<Arc<Server>>, Query(filter): Query<Filter>) -> Response {
    Json(server.status(&filter)).into_response()
}

/// What a remote client cannot otherwise see of this machine.
#[derive(Serialize)]
struct Host {
    /// `null` if it cannot be told.
    revit_processes: Option<usize>,
}

async fn host() -> Json<Host> {
    Json(Host {
        revit_processes: host::count_revit_processes().await,
    })
}

async fn submit(State(server): State<Arc<Server>>, Json(task): Json<Task>) -> Response {
    // Only the server says which project a run is for, as that decides where it writes.
    if task.context.is_some() || task.live.is_some() {
        return (
            StatusCode::BAD_REQUEST,
            "`context` and `live` cannot be sent",
        )
            .into_response();
    }
    created(server.submit(task))
}

async fn run(State(server): State<Arc<Server>>, UrlPath(id): UrlPath<String>) -> Response {
    match server.view(&id) {
        Some(view) => Json(view).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn projects(State(server): State<Arc<Server>>) -> Response {
    match server.projects() {
        Ok(projects) => Json(projects).into_response(),
        Err(error) => error.into_response(),
    }
}

pub(super) fn created(result: Result<String, (StatusCode, String)>) -> Response {
    match result {
        Ok(id) => (StatusCode::CREATED, Json(serde_json::json!({ "id": id }))).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn run_task(
    State(server): State<Arc<Server>>,
    UrlPath((project, task)): UrlPath<(String, String)>,
) -> Response {
    created(server.run_task(&project, &task))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ChainRequest {
    /// Steps to leave out.
    #[serde(default)]
    skip: Vec<Skip>,
}

async fn run_chain(
    State(server): State<Arc<Server>>,
    UrlPath((project, chain)): UrlPath<(String, String)>,
    Json(request): Json<ChainRequest>,
) -> Response {
    match server.run_chain(&project, &chain, &request.skip) {
        Ok(ids) => (
            StatusCode::CREATED,
            Json(serde_json::json!({ "id": ids[0], "ids": ids })),
        )
            .into_response(),
        Err(error) => error.into_response(),
    }
}

#[derive(Deserialize)]
struct Again {
    #[serde(default)]
    failed_only: bool,
}

async fn again(
    State(server): State<Arc<Server>>,
    UrlPath(id): UrlPath<String>,
    Json(again): Json<Again>,
) -> Response {
    created(server.again(&id, again.failed_only))
}

async fn cancel(State(server): State<Arc<Server>>, UrlPath(id): UrlPath<String>) -> StatusCode {
    server.cancel(&id)
}
