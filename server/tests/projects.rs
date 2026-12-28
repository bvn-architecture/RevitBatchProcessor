//! Running a project's task through the API. A shell stands in for Python.
#![cfg(unix)]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::extract::ConnectInfo;
use axum::http::{Request, StatusCode};
use axum::Router;
use rbp_server::project::Catalogue;
use rbp_server::runner::RunnerConfig;
use rbp_server::server::{router, Server, Settings};
use serde_json::{json, Value};
use tower::ServiceExt;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A library, two task templates and a project whose models behave as their contents say.
fn setup() -> tempfile::TempDir {
    let folder = tempfile::tempdir().unwrap();
    let at = |p: &str| folder.path().join(p);
    write(&at("library/export/export.py"), "plain");
    write(&at("library/export/2027/export.py"), "for 2027");
    write(&at("library/export/helper.py"), "");
    write(
        &at("library/export/select.py"),
        "out=$(grep '^files_out=' \"$RBP_CONTEXT\" | cut -d= -f2-)\necho chosen/ok.rvt > \"$out\"\n",
    );
    write(&at("library/export/report.py"), "cat \"$RBP_CONTEXT\"\n");
    write(
        &at("library/_tasks/export.json"),
        &json!({"uses_files": "models", "needs_values": ["prefix"],
                "scripts": ["export/export.py"], "after": ["export/report.py"]})
        .to_string(),
    );
    write(
        &at("library/_tasks/chosen.json"),
        &json!({"uses_files": "chosen", "scripts": ["export/export.py"]}).to_string(),
    );
    write(&at("root/models/a.rvt"), "ok");
    write(&at("root/models/b.rvt"), "error");
    write(&at("root/chosen/ok.rvt"), "ok");
    write(&at("shared/helper.py"), "");
    write(
        &at("projects/house.json"),
        &json!({"revit_version": 2026, "root": at("root"),
                "files": {"models": {"folder": {"path": "models"}},
                          "chosen": {"script": "export/select.py"}},
                "values": {"prefix": "NWC"},
                "tasks": ["export", "chosen", "missing"]})
        .to_string(),
    );
    write(&at("projects/broken.json"), "{");
    write(&at("root/live.rvt"), "session");
    // gather -> use -> last, where `use` reads what `gather` wrote
    write(
        &at("library/export/nothing.py"),
        ": > \"$(grep '^files_out=' \"$RBP_CONTEXT\" | cut -d= -f2-)\"\n",
    );
    for (name, set) in [
        ("gather", "models_ok"),
        ("use", "models_ok"),
        ("last", "models_ok"),
        ("none", "none"),
        ("bad", "models"),
    ] {
        write(
            &at(&format!("library/_tasks/{name}.json")),
            &json!({"uses_files": set, "scripts": ["export/export.py"],
                    "after": ["export/report.py"]})
            .to_string(),
        );
    }
    for (name, steps) in [
        ("all", vec!["gather", "none", "use"]),
        ("breaks", vec!["gather", "bad", "last"]),
    ] {
        write(
            &at(&format!("library/_chains/{name}.json")),
            &json!({"tasks": steps}).to_string(),
        );
    }
    write(&at("root/good/g.rvt"), "ok");
    write(
        &at("projects/chained.json"),
        &json!({"revit_version": 2026, "root": at("root"),
                "files": {"models": {"folder": {"path": "models"}},
                          "models_ok": {"folder": {"path": "good"}},
                          "none": {"script": "export/nothing.py"}},
                "tasks": ["use"],
                "chains": ["all", "breaks", "missing"]})
        .to_string(),
    );
    folder
}

fn open(folder: &Path, open_view: bool) -> Arc<Server> {
    open_with_places(folder, open_view, 4)
}

fn open_with_places(folder: &Path, open_view: bool, places: u32) -> Arc<Server> {
    Server::open(Settings {
        runner: RunnerConfig {
            batchrvt: env!("CARGO_BIN_EXE_fake-batchrvt").into(),
            wrapper_script: concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/task_wrapper.py").into(),
            revit_arguments: None,
            python: Some("/bin/sh".into()),
            max_instances: places,
            instance_stagger: std::time::Duration::ZERO,
        },
        data_folder: folder.join("data"),
        script_roots: Vec::new(),
        allow_commands: false,
        token: "secret".into(),
        catalogue: Some(Catalogue {
            projects: folder.join("projects"),
            tasks: folder.join("library/_tasks"),
            chains: folder.join("library/_chains"),
            flows: folder.join("flows"),
            blocks: folder.join("blocks"),
            library: folder.join("library"),
            libraries: [(2026, vec![folder.join("shared")])].into(),
        }),
        open_view,
        hosts: Vec::new(),
    })
    .unwrap()
}

struct Call<'a> {
    method: &'a str,
    url: &'a str,
    token: bool,
    host: &'a str,
    peer: &'a str,
    body: Option<Value>,
}

impl<'a> Call<'a> {
    fn new(method: &'a str, url: &'a str) -> Self {
        Self {
            method,
            url,
            token: true,
            host: "localhost:8741",
            peer: "127.0.0.1:5000",
            body: None,
        }
    }

    async fn send(self, app: &Router) -> (StatusCode, Value) {
        let mut request = Request::builder()
            .method(self.method)
            .uri(self.url)
            .header("host", self.host);
        if self.token {
            request = request.header("authorization", "Bearer secret");
        }
        if self.body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let body = self
            .body
            .map_or(Body::empty(), |b| Body::from(b.to_string()));
        let mut request = request.body(body).unwrap();
        let peer: SocketAddr = self.peer.parse().unwrap();
        request.extensions_mut().insert(ConnectInfo(peer));
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }
}

async fn finished(app: &Router, id: &str) -> Value {
    for _ in 0..200 {
        let url = format!("/api/runs/{id}");
        let (_, run) = Call::new("GET", &url).send(app).await;
        if !["queued", "running"].contains(&run["state"].as_str().unwrap()) {
            return run;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("run {id} did not finish");
}

async fn start(app: &Router, url: &str, body: Option<Value>) -> Value {
    let mut call = Call::new("POST", url);
    call.body = body;
    let (status, created) = call.send(app).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    finished(app, created["id"].as_str().unwrap()).await
}

fn names(run: &Value) -> Vec<String> {
    run["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            let path = PathBuf::from(f["path"].as_str().unwrap());
            path.file_name().unwrap().to_string_lossy().into_owned()
        })
        .collect()
}

#[tokio::test]
async fn projects_are_listed_with_their_mistakes() {
    let folder = setup();
    let app = router(open(folder.path(), false));
    let (_, projects) = Call::new("GET", "/api/projects").send(&app).await;
    assert_eq!(projects[0]["name"], "broken");
    assert!(projects[0]["error"].as_str().unwrap().contains("invalid"));
    let tasks = &projects[2]["tasks"];
    assert_eq!(tasks[0]["error"], Value::Null, "{tasks}");
    assert_eq!(tasks[0]["scripts"], json!(["export.py", "report.py"]));
    assert_eq!(tasks[1]["files"], "chosen by a script");
    assert!(tasks[2]["error"].as_str().unwrap().contains("missing"));
    let chains = &projects[1]["chains"];
    assert_eq!(chains[0]["error"], Value::Null, "{chains}");
    assert_eq!(chains[0]["tasks"], json!(["gather", "none", "use"]));
    assert!(chains[2]["error"].as_str().unwrap().contains("missing"));
}

#[tokio::test]
async fn runs_a_task_with_its_own_output_folder_and_script_copies() {
    let folder = setup();
    let server = open(folder.path(), false);
    let app = router(server.clone());
    tokio::spawn(server.clone().work());

    let run = start(&app, "/api/projects/house/tasks/export/run", None).await;
    assert_eq!(run["state"], "failed", "{run}");
    assert_eq!(names(&run), ["a.rvt", "b.rvt"]);
    let output = PathBuf::from(run["output_folder"].as_str().unwrap());
    assert!(output.is_dir());
    assert!(output.starts_with(folder.path().join("root/_Output/export")));

    let work = folder
        .path()
        .join("data/runs")
        .join(run["id"].as_str().unwrap())
        .join("work");
    let copy = work.join("scripts/export");
    assert_eq!(
        std::fs::read_to_string(copy.join("export.py")).unwrap(),
        "plain"
    );
    assert!(copy.join("helper.py").is_file());
    let seen = std::fs::read_to_string(work.join("after.log")).unwrap();
    assert!(seen.contains("value.prefix=NWC"), "{seen}");
    assert!(seen.contains(&format!("output_folder={}", output.display())));

    // Only the file which failed, in another output folder.
    let url = format!("/api/runs/{}/again", run["id"].as_str().unwrap());
    let again = start(&app, &url, Some(json!({"failed_only": true}))).await;
    assert_eq!(names(&again), ["b.rvt"]);
    assert_ne!(again["output_folder"], run["output_folder"]);

    let chosen = start(&app, "/api/projects/house/tasks/chosen/run", None).await;
    assert_eq!(chosen["state"], "succeeded", "{chosen}");
    assert_eq!(names(&chosen), ["ok.rvt"]);
}

#[tokio::test]
async fn a_newer_revit_gets_its_own_script_if_there_is_one() {
    let folder = setup();
    let project = folder.path().join("projects/house.json");
    let text = std::fs::read_to_string(&project).unwrap();
    std::fs::write(&project, text.replace("2026", "2027")).unwrap();
    let catalogue = Catalogue {
        projects: folder.path().join("projects"),
        tasks: folder.path().join("library/_tasks"),
        chains: folder.path().join("library/_chains"),
        flows: folder.path().join("flows"),
        library: folder.path().join("library"),
        libraries: Default::default(),
        blocks: folder.path().join("blocks"),
    };
    let task = catalogue.compose("house", "export").unwrap();
    assert!(task.scripts[0].ends_with("export/2027/export.py"));
    assert!(task.after[0].ends_with("export/report.py"));

    // Older than supported.
    std::fs::write(&project, text.replace("2026", "2025")).unwrap();
    assert!(catalogue.compose("house", "export").is_err());
    assert!(catalogue.compose("../projects/house", "export").is_err());
}

#[tokio::test]
async fn a_client_cannot_say_where_a_run_writes() {
    let folder = setup();
    let app = router(open(folder.path(), false));
    let mut call = Call::new("POST", "/api/tasks");
    call.body = Some(json!({"name": "x", "files": {"list": [folder.path()]},
        "scripts": [folder.path().join("library/export/export.py")],
        "context": {"project": "x", "task": "x", "root": "/", "output": "/tmp",
                    "library": "/", "values": {}}}));
    let (status, _) = call.send(&app).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn open_viewing_still_needs_the_token_to_run() {
    let folder = setup();
    let closed = router(open(folder.path(), false));
    let mut call = Call::new("GET", "/api/status");
    call.token = false;
    assert_eq!(call.send(&closed).await.0, StatusCode::UNAUTHORIZED);

    let app = router(open(folder.path(), true));
    for url in ["/api/status", "/api/projects"] {
        let mut call = Call::new("GET", url);
        call.token = false;
        call.peer = "192.168.0.20:5000";
        call.host = "192.168.0.5:8741";
        assert_eq!(call.send(&app).await.0, StatusCode::OK, "{url}");
    }
    let mut run = Call::new("POST", "/api/projects/house/tasks/export/run");
    run.token = false;
    assert_eq!(run.send(&app).await.0, StatusCode::UNAUTHORIZED);

    let mut outside = Call::new("GET", "/api/status");
    outside.peer = "8.8.8.8:5000";
    assert_eq!(outside.send(&app).await.0, StatusCode::FORBIDDEN);
    let mut rebound = Call::new("GET", "/api/status");
    rebound.host = "evil.example:8741";
    assert_eq!(rebound.send(&app).await.0, StatusCode::FORBIDDEN);
}

/// Starts a chain and returns its runs once the last has ended.
async fn start_chain(app: &Router, chain: &str, skip: &[&str]) -> Vec<Value> {
    let url = format!("/api/projects/chained/chains/{chain}/run");
    let mut call = Call::new("POST", &url);
    call.body = Some(json!({ "skip": skip }));
    let (status, created) = call.send(app).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let mut runs = Vec::new();
    for id in created["ids"].as_array().unwrap() {
        runs.push(finished(app, id.as_str().unwrap()).await);
    }
    runs
}

fn context_seen(folder: &Path, run: &Value) -> String {
    let id = run["id"].as_str().unwrap();
    std::fs::read_to_string(folder.join("data/runs").join(id).join("work/after.log")).unwrap()
}

#[tokio::test]
async fn a_chain_hands_its_output_on() {
    let folder = setup();
    let server = open(folder.path(), false);
    let app = router(server.clone());
    tokio::spawn(server.clone().work());

    let runs = start_chain(&app, "all", &[]).await;
    let state = |i: usize| runs[i]["state"].as_str().unwrap();
    assert_eq!(
        [state(0), state(1), state(2)],
        ["succeeded", "nothing_to_do", "succeeded"],
        "{runs:?}"
    );
    assert_eq!(runs[2]["chain"]["step"], 3);
    assert_eq!(runs[2]["chain"]["id"], runs[0]["id"]);
    let gathered = runs[0]["output_folder"].as_str().unwrap();
    let seen = context_seen(folder.path(), &runs[2]);
    assert!(
        seen.contains(&format!("output_of.gather={gathered}")),
        "{seen}"
    );
    assert!(!seen.contains("output_of.none="), "{seen}");

    // With the first step switched off, its last successful run stands in.
    let runs = start_chain(&app, "all", &["gather", "none"]).await;
    assert_eq!(runs.len(), 1);
    let seen = context_seen(folder.path(), &runs[0]);
    assert!(
        seen.contains(&format!("output_of.gather={gathered}")),
        "{seen}"
    );
}

#[tokio::test]
async fn a_chain_stops_at_a_failed_step() {
    let folder = setup();
    let server = open(folder.path(), false);
    let app = router(server.clone());
    tokio::spawn(server.clone().work());

    let runs = start_chain(&app, "breaks", &[]).await;
    assert_eq!(runs[1]["state"], "failed", "{runs:?}");
    assert_eq!(runs[2]["state"], "skipped", "{runs:?}");
    assert_eq!(runs[2]["output_folder"], Value::Null);
}

#[tokio::test]
async fn a_chain_step_which_does_not_exist_cannot_be_skipped() {
    let folder = setup();
    let app = router(open(folder.path(), false));
    let mut call = Call::new("POST", "/api/projects/chained/chains/all/run");
    call.body = Some(json!({"skip": ["gathr"]}));
    assert_eq!(call.send(&app).await.0, StatusCode::BAD_REQUEST);
}

const SCRIPTS: &str = "/api/projects/house/scripts";

async fn send_script(app: &Router, name: &str, text: &str) -> StatusCode {
    let request = Request::builder()
        .method("PUT")
        .uri(format!("{SCRIPTS}/{name}"))
        .header("host", "localhost")
        .header("authorization", "Bearer secret")
        .body(Body::from(text.to_string()))
        .unwrap();
    app.clone().oneshot(request).await.unwrap().status()
}

async fn post(app: &Router, url: &str, body: Value) -> (StatusCode, Value) {
    let mut call = Call::new("POST", url);
    call.body = Some(body);
    call.send(app).await
}

/// The session's run once request `number` has finished.
async fn answered(app: &Router, id: &str, number: usize) -> Value {
    for _ in 0..200 {
        let url = format!("/api/runs/{id}");
        let (_, run) = Call::new("GET", &url).send(app).await;
        let state = run["session"]["requests"][number - 1]["state"].as_str();
        if !matches!(state, Some("waiting" | "running")) {
            return run;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("request {number} was not answered");
}

#[tokio::test]
async fn scripts_are_kept_for_a_project_and_need_the_token() {
    let folder = setup();
    let app = router(open(folder.path(), true));
    assert_eq!(
        send_script(&app, "checks/walls.py", "walls").await,
        StatusCode::NO_CONTENT
    );
    let (_, names) = Call::new("GET", SCRIPTS).send(&app).await;
    assert_eq!(names, json!(["checks/walls.py"]));

    for bad in [
        "a.txt",
        ".hidden.py",
        "checks/%2E%2E/%2E%2E/x.py",
        "a%5Cb.py",
        "c%3A.py",
    ] {
        assert_eq!(
            send_script(&app, bad, "x").await,
            StatusCode::BAD_REQUEST,
            "{bad}"
        );
    }
    let url = "/api/projects/nowhere/scripts";
    assert_eq!(
        Call::new("GET", url).send(&app).await.0,
        StatusCode::NOT_FOUND
    );

    // Watching is open here, but not reading code.
    for url in [SCRIPTS.to_string(), format!("{SCRIPTS}/checks/walls.py")] {
        let mut call = Call::new("GET", &url);
        call.token = false;
        assert_eq!(call.send(&app).await.0, StatusCode::UNAUTHORIZED, "{url}");
    }
    let url = format!("{SCRIPTS}/checks/walls.py");
    assert_eq!(
        Call::new("DELETE", &url).send(&app).await.0,
        StatusCode::NO_CONTENT
    );
    let (_, names) = Call::new("GET", SCRIPTS).send(&app).await;
    assert_eq!(names, json!([]));
}

#[tokio::test]
async fn a_session_runs_one_script_after_another() {
    let folder = setup();
    let server = open(folder.path(), false);
    let app = router(server.clone());
    tokio::spawn(server.clone().work());
    send_script(&app, "good.py", "look at walls").await;
    send_script(&app, "bad.py", "fail").await;

    let run = |script: &str| json!({ "script": script });
    assert_eq!(
        post(&app, "/api/session/run", run("good.py")).await.0,
        StatusCode::CONFLICT
    );
    let start = "/api/projects/house/session";
    assert_eq!(
        post(&app, start, json!({"file": "../x.rvt"})).await.0,
        StatusCode::BAD_REQUEST
    );
    let (status, created) = post(&app, start, json!({"file": "live.rvt"})).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let id = created["id"].as_str().unwrap();
    assert_eq!(
        post(&app, start, json!({"file": "live.rvt"})).await.0,
        StatusCode::CONFLICT
    );

    let (status, asked) = post(&app, "/api/session/run", run("good.py")).await;
    assert_eq!(status, StatusCode::CREATED, "{asked}");
    let seen = answered(&app, id, 1).await;
    assert_eq!(
        seen["session"]["requests"][0]["state"], "succeeded",
        "{seen}"
    );
    assert_eq!(seen["session"]["ready"], true);

    post(&app, "/api/session/run", run("bad.py")).await;
    let seen = answered(&app, id, 2).await;
    let second = &seen["session"]["requests"][1];
    assert_eq!(second["state"], "failed", "{seen}");
    assert_eq!(second["message"], "boom");
    assert_ne!(
        second["output_folder"],
        seen["session"]["requests"][0]["output_folder"]
    );

    // A library script, and what it printed from where the request says.
    let body = json!({"script": "export/export.py", "keep_changes": true});
    post(&app, "/api/session/run", body).await;
    let seen = answered(&app, id, 3).await;
    let from = &seen["session"]["requests"][2]["console_from"];
    let url = format!("/api/runs/{id}/files/0/console?from={from}");
    let (_, console) = Call::new("GET", &url).send(&app).await;
    let text = console["text"].as_str().unwrap();
    assert!(text.starts_with("ran: plain"), "{text}");
    assert!(text.contains("keep_changes=true"), "{text}");
    assert_eq!(
        post(&app, "/api/session/run", run("none.py")).await.0,
        StatusCode::NOT_FOUND
    );

    assert_eq!(
        post(&app, "/api/session/end", json!({})).await.0,
        StatusCode::ACCEPTED
    );
    let ended = finished(&app, id).await;
    assert_eq!(ended["state"], "succeeded", "{ended}");
    assert_eq!(ended["session"]["ready"], false);
    let (_, current) = Call::new("GET", "/api/session").send(&app).await;
    assert_eq!(current, Value::Null);

    // Its history is still there after a restart.
    server.shut_down();
    let app = router(open(folder.path(), false));
    let (_, again) = Call::new("GET", &format!("/api/runs/{id}"))
        .send(&app)
        .await;
    assert_eq!(
        again["session"]["requests"][1]["state"], "failed",
        "{again}"
    );
}

#[tokio::test]
async fn a_request_which_takes_too_long_ends_the_session() {
    let folder = setup();
    let server = open(folder.path(), false);
    let app = router(server.clone());
    tokio::spawn(server.clone().work());
    send_script(&app, "slow.py", "forever").await;

    let start = "/api/projects/house/session";
    let body = json!({"file": "live.rvt", "request_seconds": 1});
    let (_, created) = post(&app, start, body).await;
    let id = created["id"].as_str().unwrap();
    post(&app, "/api/session/run", json!({"script": "slow.py"})).await;
    let ended = finished(&app, id).await;
    assert_eq!(ended["state"], "failed", "{ended}");
    let message = ended["files"][0]["message"].as_str().unwrap();
    assert!(message.contains("request 1 did not finish"), "{message}");
    assert_eq!(ended["session"]["requests"][0]["state"], "not_finished");
}

async fn put(app: &Router, url: &str, body: Value) -> (StatusCode, Value) {
    let mut call = Call::new("PUT", url);
    call.body = Some(body);
    call.send(app).await
}

#[tokio::test]
async fn a_flow_is_saved_checked_and_run() {
    let folder = setup();
    write(
        &folder.path().join("library/_tasks/reads.json"),
        &json!({"title": "Reads", "uses_files": "models_ok", "needs_output_of": ["gather"],
                "scripts": ["export/export.py"], "after": ["export/report.py"]})
        .to_string(),
    );
    let server = open(folder.path(), false);
    let app = router(server.clone());
    tokio::spawn(server.clone().work());

    let (_, blocks) = Call::new("GET", "/api/blocks").send(&app).await;
    let reads = blocks
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "reads");
    assert_eq!(reads.unwrap()["title"], "Reads");
    assert_eq!(reads.unwrap()["runs"], "both");

    // The library's chains are listed, and cannot be overwritten.
    let steps = json!({"steps": [{"task": "gather", "per_file_s": 30}, {"task": "reads"}]});
    let (status, _) = put(&app, "/api/flows/all", steps.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT);
    for (name, body) in [
        ("a.b", steps.clone()),
        ("empty", json!({"steps": []})),
        ("unknown", json!({"steps": [{"task": "nope"}]})),
    ] {
        let url = format!("/api/flows/{name}");
        assert_eq!(
            put(&app, &url, body).await.0,
            StatusCode::BAD_REQUEST,
            "{name}"
        );
    }
    let (status, said) = put(&app, "/api/flows/mine", steps).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{said}");
    let (_, flows) = Call::new("GET", "/api/flows").send(&app).await;
    let mine = flows
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["name"] == "mine");
    assert_eq!(mine.unwrap()["saved"], true);
    assert_eq!(mine.unwrap()["steps"][0]["per_file_s"], 30);

    // In the wrong order, and alone without an earlier run.
    let check = |steps: Value| json!({"project": "chained", "steps": steps});
    let backwards = check(json!([{"task": "reads"}, {"task": "gather"}]));
    let (_, result) = post(&app, "/api/flow-check", backwards).await;
    assert!(
        result[0]["problems"][0]
            .as_str()
            .unwrap()
            .contains("before"),
        "{result}"
    );
    assert_eq!(result[1]["problems"], json!([]));
    assert_eq!(result[1]["files"], "1 files");
    let alone = check(json!([{"task": "reads"}]));
    let (_, result) = post(&app, "/api/flow-check", alone.clone()).await;
    assert!(
        result[0]["problems"][0]
            .as_str()
            .unwrap()
            .contains("run it first"),
        "{result}"
    );

    let url = "/api/projects/chained/flows/mine/run";
    let (status, created) = post(&app, url, json!({})).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let last = finished(&app, created["ids"][1].as_str().unwrap()).await;
    assert_eq!(last["state"], "succeeded", "{last}");
    assert_eq!(last["chain"]["name"], "mine");
    assert_eq!(last["after_log"], true, "{last}");
    assert_eq!(last["list_log"], false);
    let (_, result) = post(&app, "/api/flow-check", alone).await;
    assert_eq!(result[0]["problems"], json!([]), "{result}");

    let url = "/api/flows/mine";
    assert_eq!(
        Call::new("DELETE", url).send(&app).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        Call::new("DELETE", url).send(&app).await.0,
        StatusCode::NOT_FOUND
    );
}

/// Adds a task which gathers the files of a folder, and one which processes them.
fn setup_gathering() -> tempfile::TempDir {
    let folder = setup();
    let at = |p: &str| folder.path().join(p);
    // lists the folder named by the step, or nothing
    write(
        &at("library/export/gather.sh.py"),
        "c=\"$RBP_CONTEXT\"\nout=$(grep '^files_out=' \"$c\" | cut -d= -f2-)\n\
         from=$(grep '^value.gather_folder=' \"$c\" | cut -d= -f2-)\n\
         : > \"$out\"\n[ -n \"$from\" ] && echo \"$from/ok.rvt\" > \"$out\"\ntrue\n",
    );
    write(
        &at("library/_tasks/gather.json"),
        &json!({"provides_files": "gathered", "scripts": ["export/gather.sh.py"],
                "settings": [{"name": "gather_folder", "label": "Folder"}]})
        .to_string(),
    );
    // no project has a file set of this name
    write(
        &at("library/_tasks/process.json"),
        &json!({"uses_files": "gathered", "scripts": ["export/export.py"]}).to_string(),
    );
    folder
}

#[tokio::test]
async fn a_gathering_step_hands_its_files_to_later_steps() {
    let folder = setup_gathering();
    let server = open(folder.path(), false);
    let app = router(server.clone());
    tokio::spawn(server.clone().work());

    let steps = json!([{"task": "gather", "values": {"gather_folder": "chosen"}},
                       {"task": "process"}]);
    let check = json!({"project": "house", "steps": steps});
    let (_, result) = post(&app, "/api/flow-check", check).await;
    assert_eq!(result[1]["problems"], json!([]), "{result}");
    assert_eq!(
        result[1]["files"],
        "gathered by an earlier step when the flow runs"
    );
    let backwards = json!({"project": "house",
                           "steps": [{"task": "process"}, {"task": "gather"}]});
    let (_, result) = post(&app, "/api/flow-check", backwards).await;
    assert_eq!(
        result[0]["problems"][0], "put gather before this step",
        "{result}"
    );

    put(&app, "/api/flows/collect", json!({ "steps": steps })).await;
    let url = "/api/projects/house/flows/collect/run";
    let (status, created) = post(&app, url, json!({})).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let gathered = finished(&app, created["ids"][0].as_str().unwrap()).await;
    assert_eq!(gathered["state"], "succeeded", "{gathered}");
    assert_eq!(names(&gathered), ["ok.rvt"]);
    // its script's output is there to show
    assert_eq!(gathered["list_log"], true);
    assert_eq!(gathered["after_log"], false);
    let processed = finished(&app, created["ids"][1].as_str().unwrap()).await;
    assert_eq!(processed["state"], "succeeded", "{processed}");
    assert_eq!(names(&processed), ["ok.rvt"]);

    // Finding nothing is not a failure: there is just nothing to do afterwards.
    put(
        &app,
        "/api/flows/nothing",
        json!({"steps": [{"task": "gather"}, {"task": "process"}]}),
    )
    .await;
    let url = "/api/projects/house/flows/nothing/run";
    let (_, created) = post(&app, url, json!({})).await;
    let processed = finished(&app, created["ids"][1].as_str().unwrap()).await;
    assert_eq!(processed["state"], "nothing_to_do", "{processed}");
}

#[tokio::test]
async fn project_settings_are_read_checked_and_saved() {
    let folder = setup();
    let server = open(folder.path(), false);
    let app = router(server.clone());

    let url = "/api/projects/house/settings";
    let (status, read) = Call::new("GET", url).send(&app).await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(read["project"]["values"]["prefix"], "NWC");
    // a task which the project lists but the library lacks
    let problems = read["problems"].to_string();
    assert!(problems.contains("task missing"), "{problems}");

    let mut project = read["project"].clone();
    project["tasks"] = json!(["export"]);
    project["values"] = json!({});
    let body = json!({"project": project, "revision": read["revision"]});
    let (status, saved) = put(&app, url, body.clone()).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert!(saved["problems"].to_string().contains("prefix"), "{saved}");
    assert!(folder.path().join("projects/house.json.bak").is_file());
    // the file has moved on since `body` was read
    assert_eq!(put(&app, url, body).await.0, StatusCode::CONFLICT);
    let taken = json!({"project": project});
    assert_eq!(put(&app, url, taken.clone()).await.0, StatusCode::CONFLICT);

    let new = "/api/projects/new one/settings".replace(' ', "%20");
    assert_eq!(put(&app, &new, taken).await.0, StatusCode::OK);
    let (_, projects) = Call::new("GET", "/api/projects").send(&app).await;
    assert!(projects.to_string().contains("new one"), "{projects}");

    for (name, change) in [
        ("old", json!({"revit_version": 2025})),
        ("relative", json!({"root": "somewhere"})),
        ("a.b", json!({})),
        ("extra", json!({"unknown": 1})),
    ] {
        let mut wrong = project.clone();
        for (key, value) in change.as_object().unwrap() {
            wrong[key] = value.clone();
        }
        let url = format!("/api/projects/{name}/settings");
        let (status, _) = put(&app, &url, json!({ "project": wrong })).await;
        assert!(status.is_client_error(), "{name}: {status}");
    }

    let (_, scripts) = Call::new("GET", "/api/library/scripts").send(&app).await;
    let scripts = scripts.to_string();
    assert!(scripts.contains("export/export.py"), "{scripts}");
}

#[tokio::test]
async fn a_task_can_be_in_a_flow_twice_and_either_left_out() {
    let folder = setup_gathering();
    let server = open(folder.path(), false);
    let app = router(server.clone());
    tokio::spawn(server.clone().work());
    // the second selection finds nothing
    let steps = json!([{"task": "gather", "values": {"gather_folder": "chosen"}},
                       {"task": "process"}, {"task": "gather"}, {"task": "process"}]);
    let (status, said) = put(&app, "/api/flows/again", json!({ "steps": steps })).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{said}");
    let url = "/api/projects/house/flows/again/run";

    for (skip, last) in [
        (json!([]), "nothing_to_do"),
        // without the second selection, the step after it takes the first one's list
        (json!([3]), "succeeded"),
    ] {
        let (status, created) = post(&app, url, json!({ "skip": skip })).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        let ids = created["ids"].as_array().unwrap();
        let run = finished(&app, ids.last().unwrap().as_str().unwrap()).await;
        assert_eq!(run["state"], last, "{skip}: {run}");
    }
    // a name leaves out every step of that task, so there is no list at all
    for skip in [json!(["gather"]), json!([5]), json!(["nope"])] {
        let (status, _) = post(&app, url, json!({ "skip": skip })).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{skip}");
    }
}

/// Projects whose files succeed only if two are being worked on at once.
fn setup_meeting() -> tempfile::TempDir {
    let folder = setup();
    let at = |p: &str| folder.path().join(p);
    for (task, set, instances) in [("meet", "m", 1), ("meet-too", "n", 1), ("pair", "m", 2)] {
        write(
            &at(&format!("library/_tasks/{task}.json")),
            &json!({"uses_files": set, "scripts": ["export/export.py"],
                    "instances": instances, "timeouts": {"per_file_s": 30}})
            .to_string(),
        );
    }
    for (name, other) in [("one", "two"), ("two", "one"), ("three", "one")] {
        write(&at(&format!("root/meet/{name}.rvt")), "meet");
        write(
            &at(&format!("projects/{name}.json")),
            &json!({"revit_version": 2026, "root": at("root"),
                    "files": {"m": {"list": [format!("meet/{name}.rvt")]},
                              "n": {"list": [format!("meet/{other}.rvt")]}},
                    "tasks": ["meet", "meet-too", "pair"]})
            .to_string(),
        );
    }
    folder
}

async fn meet<const N: usize>(app: &Router, runs: [(&str, &str); N]) -> [String; N] {
    let mut ids = Vec::new();
    for (project, task) in runs {
        let url = format!("/api/projects/{project}/tasks/{task}/run");
        let (status, created) = post(app, &url, json!({})).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        ids.push(created["id"].as_str().unwrap().to_string());
    }
    ids.try_into().unwrap()
}

#[tokio::test]
async fn runs_of_different_projects_go_side_by_side() {
    let folder = setup_meeting();
    let server = open(folder.path(), false);
    let app = router(server.clone());
    let ids = meet(&app, [("one", "meet"), ("two", "meet")]).await;
    tokio::spawn(server.clone().work());
    for id in ids {
        assert_eq!(finished(&app, &id).await["state"], "succeeded");
    }
}

/// The status once the run `id` is running.
async fn while_running(app: &Router, id: &str) -> Value {
    for _ in 0..100 {
        let (_, status) = Call::new("GET", "/api/status").send(app).await;
        if status["running"][0]["id"] == id {
            return status;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("run {id} was not seen running");
}

#[tokio::test]
async fn runs_wait_for_their_project_and_for_room() {
    for (second, places, waits_for) in [
        (("one", "meet-too"), 4, "the run before it on one"),
        (("two", "meet"), 1, "a free Revit instance"),
    ] {
        let folder = setup_meeting();
        let server = open_with_places(folder.path(), false, places);
        let app = router(server.clone());
        let ids = meet(&app, [("one", "meet"), second]).await;
        tokio::spawn(server.clone().work());
        let status = while_running(&app, &ids[0]).await;
        assert_eq!(status["queued"][0]["waiting"], waits_for, "{status}");
        assert_eq!(status["revit"]["in_use"], 1);
        assert_eq!(status["revit"]["limit"], places);
        // alone, the first one gives up waiting for the other
        assert_eq!(finished(&app, &ids[0]).await["state"], "failed");
        assert_eq!(finished(&app, &ids[1]).await["state"], "succeeded");
    }
}

#[tokio::test]
async fn a_run_waits_for_all_its_instances_and_is_not_overtaken() {
    let folder = setup_meeting();
    // one place is left, which the second run cannot use and the third must not take
    let server = open_with_places(folder.path(), false, 2);
    let app = router(server.clone());
    let ids = meet(&app, [("one", "meet"), ("two", "pair"), ("three", "meet")]).await;
    tokio::spawn(server.clone().work());
    let status = while_running(&app, &ids[0]).await;
    assert_eq!(status["running"].as_array().unwrap().len(), 1, "{status}");
    assert_eq!(status["queued"][0]["waiting"], "2 free Revit instances");
    for id in ids {
        finished(&app, &id).await;
    }
}

#[tokio::test]
async fn a_block_is_made_from_a_sent_script_and_run() {
    let folder = setup();
    let server = open(folder.path(), false);
    let app = router(server.clone());
    tokio::spawn(server.clone().work());

    for (name, text) in [("checks/walls.py", "plain"), ("helper.py", "")] {
        let url = format!("/api/projects/house/scripts/{name}");
        let mut call = Call::new("PUT", &url);
        call.body = Some(Value::String(text.into()));
        assert!(call.send(&app).await.0.is_success(), "{name}");
    }
    let task = json!({"title": "Check walls", "uses_files": "models", "scripts": []});
    let source = json!({"project": "house", "script": "checks/walls.py"});
    let url = "/api/blocks/walls";
    let (status, _) = put(&app, url, json!({ "task": task })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "no script");
    let new = json!({"task": task, "source": source});
    let (status, made) = put(&app, url, new.clone()).await;
    assert_eq!(status, StatusCode::OK, "{made}");
    assert_eq!(made["task"]["scripts"][0], "block/checks/walls.py");
    assert!(folder.path().join("blocks/walls/block/helper.py").is_file());
    // taken, and a name of the library's
    assert_eq!(put(&app, url, new.clone()).await.0, StatusCode::CONFLICT);
    let (status, _) = put(&app, "/api/blocks/export", new.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT);
    for wrong in [
        json!({"task": task, "source": {"project": "house", "script": "../walls.py"}}),
        json!({"task": task, "source": {"project": "house", "script": "none.py"}}),
        json!({"task": {"scripts": []}, "source": source}),
    ] {
        let (status, _) = put(&app, "/api/blocks/other", wrong.clone()).await;
        assert!(status.is_client_error(), "{wrong}");
    }

    let (_, blocks) = Call::new("GET", "/api/blocks").send(&app).await;
    let listed = blocks
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == "walls");
    assert_eq!(listed.unwrap()["made"], true, "{blocks}");

    let steps = json!({"steps": [{"task": "walls"}]});
    put(&app, "/api/flows/checking", steps).await;
    let url_run = "/api/projects/house/flows/checking/run";
    let (status, created) = post(&app, url_run, json!({})).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let run = finished(&app, created["ids"][0].as_str().unwrap()).await;
    // one of the two models is made to fail; both ran the block's own copy
    assert_eq!(run["state"], "failed", "{run}");
    assert_eq!(run["files"][0]["state"], "succeeded", "{run}");

    // in use, so it stays
    assert_eq!(
        Call::new("DELETE", url).send(&app).await.0,
        StatusCode::CONFLICT
    );
    // changed without copying the scripts again
    let mut changed = json!({"task": made["task"], "revision": made["revision"]});
    changed["task"]["title"] = json!("Walls");
    let (status, saved) = put(&app, url, changed.clone()).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["task"]["scripts"][0], "block/checks/walls.py");
    assert_eq!(saved["used_by"], json!(["flow checking"]));
    assert_eq!(put(&app, url, changed).await.0, StatusCode::CONFLICT);

    Call::new("DELETE", "/api/flows/checking").send(&app).await;
    assert_eq!(
        Call::new("DELETE", url).send(&app).await.0,
        StatusCode::NO_CONTENT
    );
    assert!(!folder.path().join("blocks/walls").exists());
}

#[tokio::test]
async fn a_projects_files_can_be_listed() {
    let folder = setup();
    let app = router(open(folder.path(), false));
    let (status, files) = Call::new("GET", "/api/projects/house/files")
        .send(&app)
        .await;
    assert_eq!(status, StatusCode::OK, "{files}");
    let names: Vec<&str> = files
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(names.len() >= 2, "{files}");
    assert!(names.iter().all(|n| !n.starts_with('/')), "{files}");
    let (status, _) = Call::new("GET", "/api/projects/none/files")
        .send(&app)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
