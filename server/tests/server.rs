use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use rbp_server::runner::RunnerConfig;
use rbp_server::server::{router, Server, Settings};
use serde_json::{json, Value};
use tower::ServiceExt;

fn open(folder: &Path) -> Arc<Server> {
    Server::open(Settings {
        runner: RunnerConfig {
            batchrvt: env!("CARGO_BIN_EXE_fake-batchrvt").into(),
            wrapper_script: concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/task_wrapper.py").into(),
            revit_arguments: None,
            python: None,
            max_instances: 4,
            instance_stagger: std::time::Duration::ZERO,
        },
        data_folder: folder.join("data"),
        script_roots: vec![folder.join("scripts")],
        allow_commands: false,
        token: "secret".into(),
        catalogue: None,
        open_view: false,
        hosts: Vec::new(),
    })
    .unwrap()
}

fn setup() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("scripts")).unwrap();
    std::fs::write(folder.path().join("scripts/audit.py"), "").unwrap();
    std::fs::write(folder.path().join("outside.py"), "").unwrap();
    folder
}

fn task(folder: &Path, behaviour: &str, script: &str) -> Value {
    let model = folder.join(format!("{behaviour}.rvt"));
    std::fs::write(&model, behaviour).unwrap();
    json!({"name": behaviour, "files": {"list": [model]}, "scripts": [folder.join(script)]})
}

async fn call(app: &Router, method: &str, url: &str, body: Option<&Value>) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(url)
        .header("authorization", "Bearer secret");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let body = body.map_or(Body::empty(), |b| Body::from(b.to_string()));
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn wait_for(app: &Router, id: &str, done: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..200 {
        let (_, run) = call(app, "GET", &format!("/api/runs/{id}"), None).await;
        if done(&run) {
            return run;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("run {id} did not get there");
}

#[tokio::test]
async fn api_needs_the_token_and_the_page_does_not() {
    let folder = setup();
    let app = router(open(folder.path()));
    let get = |url: &str| Request::builder().uri(url).body(Body::empty()).unwrap();
    let status = app.clone().oneshot(get("/api/status")).await.unwrap();
    assert_eq!(status.status(), StatusCode::UNAUTHORIZED);
    let page = app.clone().oneshot(get("/")).await.unwrap();
    assert_eq!(page.status(), StatusCode::OK);
}

#[tokio::test]
async fn refuses_unapproved_scripts_and_commands() {
    let folder = setup();
    let app = router(open(folder.path()));
    for script in ["outside.py", "scripts/../outside.py"] {
        let task = task(folder.path(), "ok", script);
        let (status, _) = call(&app, "POST", "/api/tasks", Some(&task)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{script}");
    }
    let mut command = task(folder.path(), "ok", "scripts/audit.py");
    command["files"] = json!({"command": {"program": "whoami"}});
    let (status, _) = call(&app, "POST", "/api/tasks", Some(&command)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // No Python was given, and the search path is limited like the scripts are.
    for (key, value) in [
        ("after", json!([folder.path().join("scripts/audit.py")])),
        ("python_path", json!([folder.path()])),
    ] {
        let mut task = task(folder.path(), "ok", "scripts/audit.py");
        task[key] = value;
        let (status, _) = call(&app, "POST", "/api/tasks", Some(&task)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{key}");
    }
}

#[tokio::test]
async fn shows_the_file_script_and_progress_while_running() {
    let folder = setup();
    let server = open(folder.path());
    let app = router(server.clone());
    tokio::spawn(server.clone().work());
    let task = task(folder.path(), "progress", "scripts/audit.py");
    let (status, created) = call(&app, "POST", "/api/tasks", Some(&task)).await;
    assert_eq!(status, StatusCode::CREATED);
    let id = created["id"].as_str().unwrap();

    let running = wait_for(&app, id, |run| {
        run["files"][0]["activity"]["progress"]["current"].is_u64()
    })
    .await;
    let activity = &running["files"][0]["activity"];
    assert_eq!(activity["script"]["name"], "audit.py");
    assert_eq!(activity["progress"]["label"], "Checking walls");
    assert_eq!(activity["progress"]["total"], 5);
    let (_, status) = call(&app, "GET", "/api/status", None).await;
    assert_eq!(status["running"][0]["id"], id);

    let finished = wait_for(&app, id, |run| run["state"] == "succeeded").await;
    assert!(finished["files"][0]["activity"].is_null());

    let url = format!("/api/runs/{id}/files/0/console");
    let (_, console) = call(&app, "GET", &url, None).await;
    assert!(console["text"]
        .as_str()
        .unwrap()
        .contains("Checking walls: 5 of 5"));
    let next = console["next"].as_u64().unwrap();
    let (_, more) = call(&app, "GET", &format!("{url}?from={next}"), None).await;
    assert_eq!(more["text"], "");
    let missing = format!("/api/runs/{id}/files/9/console");
    assert_eq!(
        call(&app, "GET", &missing, None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn queue_cancel_and_restart() {
    let folder = setup();
    let server = open(folder.path());
    let app = router(server.clone());
    let submit = |behaviour: &str| task(folder.path(), behaviour, "scripts/audit.py");
    let mut ids = Vec::new();
    for behaviour in ["hang", "ok", "never_start"] {
        let (_, created) = call(&app, "POST", "/api/tasks", Some(&submit(behaviour))).await;
        ids.push(created["id"].as_str().unwrap().to_string());
    }
    let cancel = format!("/api/runs/{}/cancel", ids[2]);
    assert_eq!(
        call(&app, "POST", &cancel, None).await.0,
        StatusCode::ACCEPTED
    );
    assert_eq!(
        call(&app, "POST", &cancel, None).await.0,
        StatusCode::CONFLICT
    );

    // Stop the server while the first run is in progress.
    let worker = tokio::spawn(server.clone().work());
    wait_for(&app, &ids[0], |run| run["files"][0]["state"] == "running").await;
    server.shut_down();
    worker.await.unwrap();

    let server = open(folder.path());
    let app = router(server.clone());
    let state = |run: Value| run["state"].as_str().unwrap().to_string();
    let mut states = Vec::new();
    for id in &ids {
        states.push(state(
            call(&app, "GET", &format!("/api/runs/{id}"), None).await.1,
        ));
    }
    assert_eq!(states, ["interrupted", "queued", "cancelled"]);

    tokio::spawn(server.clone().work());
    wait_for(&app, &ids[1], |run| run["state"] == "succeeded").await;
}

/// The policy refuses inline and foreign code, so everything a page asks for must come from here.
#[tokio::test]
async fn the_pages_may_load_every_file_they_ask_for() {
    let folder = setup();
    let app = router(open(folder.path()));
    for page in ["/", "/flows"] {
        let request = Request::get(page).body(Body::empty()).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        assert_eq!(
            response.headers()["content-security-policy"],
            "default-src 'self'"
        );
        let html = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let html = String::from_utf8(html.to_vec()).unwrap();
        assert!(!html.contains("<style") && !html.contains("<script>"));
        let files: Vec<&str> = html
            .split(['<', '>'])
            .filter(|tag| tag.starts_with("script") || tag.starts_with("link"))
            .filter_map(|tag| tag.split_once("=\"/").map(|(_, rest)| rest))
            .filter_map(|rest| rest.split('"').next())
            .collect();
        assert_eq!(files.len(), 2, "{files:?}");
        for file in files {
            let request = Request::get(format!("/{file}"))
                .body(Body::empty())
                .unwrap();
            let response = app.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{file}");
        }
    }
}

#[tokio::test]
async fn recent_runs_can_be_asked_for_by_time() {
    let folder = setup();
    let app = router(open(folder.path()));
    // Cancelled while queued, so that it is finished without a worker.
    let task = task(folder.path(), "ok", "scripts/audit.py");
    let (_, created) = call(&app, "POST", "/api/tasks", Some(&task)).await;
    let id = created["id"].as_str().unwrap();
    call(&app, "POST", &format!("/api/runs/{id}/cancel"), None).await;
    let at: u64 = id.parse().unwrap();

    for (range, expected) in [
        (format!("since={at}"), 1),
        (format!("since={}", at + 1), 0),
        (format!("until={at}"), 0),
        (format!("since={at}&until={}", at + 1), 1),
        ("state=cancelled".to_string(), 1),
        ("state=failed".to_string(), 0),
        (format!("state=cancelled&until={at}"), 0),
    ] {
        let url = format!("/api/status?{range}");
        let (status, answer) = call(&app, "GET", &url, None).await;
        assert_eq!(status, StatusCode::OK, "{range}");
        assert_eq!(
            answer["recent"].as_array().unwrap().len(),
            expected,
            "{range}"
        );
        assert_eq!(answer["not_shown"], 0);
    }
    let (status, _) = call(&app, "GET", "/api/status?since=today", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}
