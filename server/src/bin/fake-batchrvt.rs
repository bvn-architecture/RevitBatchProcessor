//! Stands in for `BatchRvt.exe` so the runner can be tested without Revit.
//!
//! The content of the "model" file says how to behave.

use std::io::Write;
use std::path::Path;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let option = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .with_context(|| format!("missing {name}"))
    };
    option("--task_script")?;
    let list = std::fs::read_to_string(option("--file_list")?)?;
    let model = Path::new(list.lines().next().context("empty file list")?);
    let job: Value = serde_json::from_str(&std::fs::read_to_string(option("--task_data")?)?)?;
    let events = job["events_path"].as_str().context("no events_path")?;
    let emit = |event: Value| -> Result<()> {
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(events)?;
        writeln!(file, "{event}")?;
        Ok(())
    };
    let started = json!({"event": "started"});
    let ok = json!({"event": "finished", "status": "ok"});
    let failed = json!({"event": "finished", "status": "error", "message": "boom"});
    let forever = || std::thread::sleep(Duration::from_secs(600));

    match std::fs::read_to_string(model)?.trim() {
        "ok" => {
            emit(started)?;
            emit(ok)?;
        }
        "error" => {
            emit(started)?;
            emit(failed)?;
        }
        "error_once" => {
            let marker = model.with_extension("tried");
            emit(started)?;
            if marker.exists() {
                emit(ok)?;
            } else {
                std::fs::write(marker, "")?;
                emit(failed)?;
            }
        }
        // Succeeds only if another "meet" file is processed at the same time.
        "meet" => {
            emit(started)?;
            std::fs::write(model.with_extension("here"), "")?;
            let folder = model.parent().context("no folder")?;
            let arrived = || {
                std::fs::read_dir(folder).map(|entries| {
                    entries
                        .filter_map(|e| e.ok())
                        .filter(|e| e.path().extension().is_some_and(|x| x == "here"))
                        .count()
                })
            };
            let mut waited = 0;
            while arrived()? < 2 && waited < 30 {
                std::thread::sleep(Duration::from_millis(100));
                waited += 1;
            }
            emit(if arrived()? >= 2 { ok } else { failed })?;
        }
        // A live session. A sent script's text says how its request goes.
        "session" => {
            emit(started)?;
            emit(json!({"event": "ready"}))?;
            let requests = Path::new(
                job["session"]["requests"]
                    .as_str()
                    .context("no requests folder")?,
            );
            let mut number = 1;
            loop {
                let path = requests.join(format!("{number:04}.json"));
                if path.is_file() {
                    let request: Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
                    let text =
                        std::fs::read_to_string(request["script"].as_str().context("no script")?)?;
                    emit(json!({"event": "request", "number": number}))?;
                    println!("ran: {}", text.trim());
                    println!("keep_changes={}", request["keep_changes"]);
                    if text.contains("forever") {
                        forever();
                    }
                    let good = !text.contains("fail");
                    let message = if good { "" } else { "boom" };
                    emit(json!({"event": "request_done", "number": number,
                                "ok": good, "message": message}))?;
                    number += 1;
                } else if requests.join("end").is_file() {
                    emit(ok)?;
                    break;
                } else {
                    std::thread::sleep(Duration::from_millis(50));
                }
            }
        }
        "crash" => {
            emit(started)?;
            std::process::exit(3);
        }
        "no_start" => {}
        "never_start" => forever(),
        "progress" => {
            println!("12:00:00 : Processing file (1 of 1): a.rvt");
            emit(started)?;
            emit(json!({"event": "script", "name": "audit.py", "number": 1, "count": 2}))?;
            let steps: u64 = std::env::var("FAKE_STEPS")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(5);
            for step in 1..=steps {
                println!("12:00:01 : \t- Checking walls: {step} of {steps} in 00:00:01");
                std::thread::sleep(Duration::from_millis(300));
            }
            emit(ok)?;
        }
        "hang" => {
            // A grandchild, as Revit is to BatchRvt. It must die with its parent.
            #[cfg(unix)]
            {
                let child = std::process::Command::new("sleep").arg("600").spawn()?;
                std::fs::write(model.with_extension("pid"), child.id().to_string())?;
            }
            emit(started)?;
            forever();
        }
        "hang_on_exit" => {
            emit(started)?;
            emit(ok)?;
            forever();
        }
        "check_viewer" => {
            emit(started)?;
            let arguments = std::env::var("BATCHRVT__REVIT_ARGUMENTS").unwrap_or_default();
            emit(if arguments == "/viewer" { ok } else { failed })?;
        }
        other => bail!("unknown behaviour {other}"),
    }
    Ok(())
}
