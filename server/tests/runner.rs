use std::path::{Path, PathBuf};
use std::time::Duration;

use rbp_server::report::{FileState, Report, RunState};
use rbp_server::runner::{self, RunnerConfig};
use rbp_server::task::{FileSource, Task, Then};
use tempfile::TempDir;
use tokio_util::sync::CancellationToken;

fn config() -> RunnerConfig {
    RunnerConfig {
        batchrvt: env!("CARGO_BIN_EXE_fake-batchrvt").into(),
        wrapper_script: concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/task_wrapper.py").into(),
        revit_arguments: None,
        python: None,
        max_instances: 4,
        instance_stagger: std::time::Duration::ZERO,
    }
}

/// One fake model per behaviour, and a task over all of them.
fn setup(behaviours: &[&str]) -> (TempDir, Task) {
    let folder = tempfile::tempdir().unwrap();
    let mut files = Vec::new();
    for (i, behaviour) in behaviours.iter().enumerate() {
        let path = folder.path().join(format!("model {i}.rvt"));
        std::fs::write(&path, behaviour).unwrap();
        files.push(path);
    }
    let script = folder.path().join("audit.py");
    std::fs::write(&script, "").unwrap();
    let mut task: Task = serde_json::from_value(serde_json::json!({
        "name": "test",
        "files": {"list": files},
        "scripts": [script],
    }))
    .unwrap();
    task.timeouts.startup_s = 5;
    task.timeouts.per_file_s = 2;
    task.timeouts.exit_grace_s = 1;
    task.validate().unwrap();
    (folder, task)
}

async fn run_with(config: RunnerConfig, task: &Task, folder: &Path) -> Report {
    runner::run(
        &config,
        task,
        &folder.join("run"),
        &CancellationToken::new(),
    )
    .await
    .unwrap()
}

async fn run(task: &Task, folder: &Path) -> Report {
    run_with(config(), task, folder).await
}

fn states(report: &Report) -> Vec<FileState> {
    report.files.iter().map(|f| f.state).collect()
}

#[tokio::test]
async fn each_outcome_is_reported() {
    let (folder, task) = setup(&["ok", "error", "crash", "no_start", "hang_on_exit"]);
    let report = run(&task, folder.path()).await;
    use FileState::*;
    assert_eq!(
        states(&report),
        [Succeeded, ScriptError, RevitCrashed, NotStarted, Succeeded]
    );
    assert_eq!(report.state, RunState::Failed);
    let saved = std::fs::read_to_string(folder.path().join("run/report.json")).unwrap();
    assert_eq!(
        serde_json::from_str::<Report>(&saved).unwrap().state,
        RunState::Failed
    );
}

#[tokio::test]
async fn startup_and_file_time_limits() {
    let (folder, mut task) = setup(&["never_start", "hang"]);
    task.timeouts.startup_s = 2;
    let report = run(&task, folder.path()).await;
    assert_eq!(states(&report), [FileState::TimedOut, FileState::TimedOut]);
    assert!(report.files[0]
        .message
        .as_ref()
        .unwrap()
        .contains("no script started"));
    assert!(report.files[1]
        .message
        .as_ref()
        .unwrap()
        .contains("did not finish"));
    #[cfg(unix)]
    assert_dead(&folder.path().join("model 1.pid")).await;
}

#[cfg(unix)]
async fn assert_dead(pid_file: &Path) {
    let pid = std::fs::read_to_string(pid_file).unwrap();
    for _ in 0..50 {
        let alive = std::process::Command::new("kill")
            .args(["-0", &pid])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success();
        if !alive {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("grandchild {pid} is still running");
}

#[tokio::test]
async fn retries_only_when_asked() {
    let (folder, mut task) = setup(&["error_once"]);
    task.on_failure.retries = 2;
    let report = run(&task, folder.path()).await;
    assert_eq!(report.state, RunState::Succeeded);
    assert_eq!(report.files[0].attempts, 2);
    assert!(report.files[0].message.is_none());
}

#[tokio::test]
async fn abort_skips_the_rest() {
    let (folder, mut task) = setup(&["error", "ok"]);
    task.on_failure.then = Then::AbortTask;
    let report = run(&task, folder.path()).await;
    assert_eq!(
        states(&report),
        [FileState::ScriptError, FileState::Skipped]
    );
    assert_eq!(report.state, RunState::Aborted);
}

#[tokio::test]
async fn task_time_limit() {
    let (folder, mut task) = setup(&["hang", "ok"]);
    task.timeouts.per_file_s = 60;
    task.timeouts.task_s = Some(2);
    let report = run(&task, folder.path()).await;
    assert_eq!(states(&report), [FileState::TimedOut, FileState::Skipped]);
    assert_eq!(report.state, RunState::TimedOut);
}

#[tokio::test]
async fn cancel_stops_the_run() {
    let (folder, mut task) = setup(&["hang", "ok"]);
    task.timeouts.per_file_s = 60;
    let cancel = CancellationToken::new();
    let later = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(1)).await;
        later.cancel();
    });
    let report = runner::run(&config(), &task, &folder.path().join("run"), &cancel)
        .await
        .unwrap();
    assert_eq!(states(&report), [FileState::Cancelled, FileState::Skipped]);
    assert_eq!(report.state, RunState::Cancelled);
}

#[tokio::test]
async fn missing_file_and_viewer_arguments() {
    let (folder, mut task) = setup(&["check_viewer"]);
    let FileSource::List(files) = &mut task.files else {
        unreachable!()
    };
    files.push(PathBuf::from("/no/such/model.rvt"));
    let mut viewer = config();
    viewer.revit_arguments = Some("/viewer".into());
    let report = run_with(viewer, &task, folder.path()).await;
    assert_eq!(
        states(&report),
        [FileState::Succeeded, FileState::MissingFile]
    );
}

#[tokio::test]
async fn folder_source_leaves_out_backups() {
    let (folder, mut task) = setup(&["ok"]);
    let models = folder.path().join("models/sub");
    std::fs::create_dir_all(&models).unwrap();
    for name in ["a.rvt", "a.0001.rvt", "b.RFA", "notes.txt"] {
        std::fs::write(models.join(name), "ok").unwrap();
    }
    task.files = FileSource::Folder {
        path: folder.path().join("models"),
        recursive: true,
    };
    let report = run(&task, folder.path()).await;
    let names: Vec<_> = report
        .files
        .iter()
        .map(|f| f.path.file_name().unwrap())
        .collect();
    assert_eq!(names, ["a.rvt", "b.RFA"]);
}

#[cfg(unix)]
#[tokio::test]
async fn command_source() {
    let (folder, mut task) = setup(&["ok"]);
    let command = |script: String| FileSource::Command {
        program: "sh".into(),
        args: vec!["-c".into(), script],
        timeout_s: 10,
    };
    task.files = command(format!(
        "echo '{}/model 0.rvt'; echo",
        folder.path().display()
    ));
    assert_eq!(run(&task, folder.path()).await.state, RunState::Succeeded);

    task.files = command("exit 2".into());
    let report = runner::run(
        &config(),
        &task,
        &folder.path().join("run2"),
        &CancellationToken::new(),
    )
    .await
    .unwrap();
    assert_eq!(report.state, RunState::Error);
}

#[test]
fn unknown_settings_are_rejected() {
    let task = r#"{"name":"a","files":{"list":["a.rvt"]},"scripts":["a.py"],"pre":[]}"#;
    assert!(serde_json::from_str::<Task>(task).is_err());
}

/// A shell stands in for Python.
#[cfg(unix)]
#[tokio::test]
async fn after_scripts_run_once_the_files_are_done() {
    let mut config = config();
    config.python = Some("/bin/sh".into());

    let (folder, mut task) = setup(&["ok", "error"]);
    let after = folder.path().join("after.py");
    std::fs::write(&after, "echo \"path=$IRONPYTHONPATH\"").unwrap();
    task.after = vec![after.clone()];
    task.python_path = vec![folder.path().to_path_buf()];
    let report = run_with(config.clone(), &task, folder.path()).await;
    assert_eq!(report.state, RunState::Failed);
    assert_eq!(report.message, None);
    let log = std::fs::read_to_string(folder.path().join("run/after.log")).unwrap();
    assert_eq!(log, format!("path={}\n", folder.path().display()));

    // Its failure fails a run whose files all succeeded.
    let (folder, mut task) = setup(&["ok"]);
    let after = folder.path().join("after.py");
    std::fs::write(&after, "exit 3").unwrap();
    task.after = vec![after.clone()];
    let report = run_with(config.clone(), &task, folder.path()).await;
    assert_eq!(report.state, RunState::Failed);
    assert!(report.message.unwrap().starts_with("after.py: failed"));

    // Nothing to work on, so it does not run.
    let (folder, mut task) = setup(&["error"]);
    task.after = vec![after.clone()];
    run_with(config.clone(), &task, folder.path()).await;
    assert!(!folder.path().join("run/after.log").exists());

    // A time limit stops it.
    let (folder, mut task) = setup(&["ok"]);
    std::fs::write(&after, "sleep 600").unwrap();
    task.after = vec![after];
    task.timeouts.after_s = 1;
    let report = run_with(config, &task, folder.path()).await;
    assert!(report.message.unwrap().contains("stopped"));

    // Without Python the files are not touched.
    let (folder, mut task) = setup(&["ok"]);
    task.after = vec![task.scripts[0].clone()];
    let report = run(&task, folder.path()).await;
    assert_eq!(report.state, RunState::Error);
    assert!(report.files.is_empty());
}

#[cfg(unix)]
#[tokio::test]
async fn a_before_script_which_fails_opens_nothing() {
    let mut config = config();
    config.python = Some("/bin/sh".into());

    let (folder, mut task) = setup(&["ok"]);
    let before = folder.path().join("before.py");
    std::fs::write(&before, "echo ready; exit 3").unwrap();
    let after = folder.path().join("after.py");
    std::fs::write(&after, "echo after").unwrap();
    task.before = vec![before];
    task.after = vec![after];
    let report = run_with(config.clone(), &task, folder.path()).await;
    assert_eq!(report.state, RunState::Error);
    assert!(report.files.is_empty());
    assert!(report.message.unwrap().starts_with("before.py: failed"));
    assert!(!folder.path().join("run/after.log").exists());

    // one which always runs does so then too
    let (again, _) = setup(&["ok"]);
    task.after_always = true;
    let report = run_with(config, &task, again.path()).await;
    assert_eq!(report.state, RunState::Error);
    assert!(again.path().join("run/after.log").exists());
}

#[cfg(unix)]
#[tokio::test]
async fn an_after_script_which_always_runs_is_given_the_results() {
    let mut config = config();
    config.python = Some("/bin/sh".into());

    let (folder, mut task) = setup(&["error"]);
    let after = folder.path().join("after.py");
    std::fs::write(&after, "cat \"$RBP_RUN_FOLDER/results.txt\"").unwrap();
    task.after = vec![after];
    task.after_always = true;
    let report = run_with(config, &task, folder.path()).await;
    assert_eq!(report.state, RunState::Failed);
    let log = std::fs::read_to_string(folder.path().join("run/after.log")).unwrap();
    let columns: Vec<&str> = log.trim_end().splitn(3, '\t').collect();
    assert_eq!(columns[0], "script_error");
    assert!(columns[2].ends_with("model 0.rvt"), "{log}");
}

#[tokio::test]
async fn a_cloud_model_is_not_looked_for_on_disk() {
    let (folder, mut task) = setup(&["ok"]);
    let line = "2026 75b6464c-ba0f-4529-b049-0de9e473c2d6 0d54b8cc-3837-4df2-8c8e-0a94f4828868 AUS";
    task.files = FileSource::List(vec![line.into()]);
    let report = run(&task, folder.path()).await;
    assert_ne!(report.files[0].state, FileState::MissingFile);
    let list =
        std::fs::read_to_string(folder.path().join("run/file-0001/attempt-1/files.txt")).unwrap();
    assert_eq!(list, format!("{line}\n"));
}

#[tokio::test]
async fn instances_work_at_the_same_time() {
    let (folder, mut task) = setup(&["meet", "meet", "ok", "error", "ok"]);
    task.instances = 2;
    task.timeouts.per_file_s = 10;
    let report = run(&task, folder.path()).await;
    use FileState::*;
    assert_eq!(
        states(&report),
        [Succeeded, Succeeded, Succeeded, ScriptError, Succeeded]
    );
    assert_eq!(report.state, RunState::Failed);
}

#[tokio::test]
async fn one_instance_only_if_the_server_allows_no_more() {
    let (folder, mut task) = setup(&["meet", "meet"]);
    task.instances = 2;
    task.timeouts.per_file_s = 10;
    let config = RunnerConfig {
        max_instances: 1,
        ..config()
    };
    let report = run_with(config, &task, folder.path()).await;
    // the first waits for the second in vain
    assert_eq!(
        states(&report),
        [FileState::ScriptError, FileState::Succeeded]
    );
}

#[tokio::test]
async fn a_task_sets_how_far_apart_its_instances_start() {
    let (folder, mut task) = setup(&["meet", "meet"]);
    task.instances = 2;
    task.instance_stagger_s = Some(1);
    task.timeouts.per_file_s = 10;
    let began = std::time::Instant::now();
    let report = run(&task, folder.path()).await;
    assert_eq!(report.state, RunState::Succeeded);
    assert!(began.elapsed() >= Duration::from_secs(1));
}
