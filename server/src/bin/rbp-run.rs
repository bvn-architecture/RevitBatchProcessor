//! Runs a single task file from the command line.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{bail, ensure, Context, Result};
use rbp_server::report::RunState;
use rbp_server::runner::{self, RunnerConfig};
use rbp_server::task::Task;
use tokio_util::sync::CancellationToken;

const USAGE: &str = "usage: rbp-run <task.json> --batchrvt <path to BatchRvt.exe> \
[--wrapper <task_wrapper.py>] [--runs <folder>] [--viewer] [--python <ipy.exe>]";

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let (mut task, mut batchrvt, mut revit_arguments) = (None, None, None);
    let mut wrapper = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/scripts/task_wrapper.py"
    ));
    let mut runs = PathBuf::from("runs");
    let mut python = None;
    while let Some(arg) = args.next() {
        let mut value = || args.next().map(PathBuf::from).context(USAGE);
        match arg.to_str() {
            Some("--batchrvt") => batchrvt = Some(value()?),
            Some("--wrapper") => wrapper = value()?,
            Some("--runs") => runs = value()?,
            Some("--python") => python = Some(value()?),
            Some("--viewer") => revit_arguments = Some("/viewer".to_string()),
            Some(other) if other.starts_with("--") => bail!("unknown option {other}\n{USAGE}"),
            _ if task.is_none() => task = Some(PathBuf::from(arg)),
            _ => bail!(USAGE),
        }
    }
    let task = Task::load(&task.context(USAGE)?)?;
    let config = RunnerConfig {
        batchrvt: std::path::absolute(batchrvt.context(USAGE)?)?,
        wrapper_script: std::path::absolute(wrapper)?,
        revit_arguments,
        python,
        // the task file says how many
        max_instances: u32::MAX,
        instance_stagger: std::time::Duration::from_secs(30),
    };
    ensure!(
        config.batchrvt.is_file(),
        "not found: {}",
        config.batchrvt.display()
    );
    ensure!(
        config.wrapper_script.is_file(),
        "not found: {}",
        config.wrapper_script.display()
    );

    let cancel = CancellationToken::new();
    let on_interrupt = cancel.clone();
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            on_interrupt.cancel();
        }
    });

    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let run_folder = runs.join(format!("run-{stamp}"));
    let report = runner::run(&config, &task, &run_folder, &cancel).await?;
    println!("{}", serde_json::to_string_pretty(&report)?);
    eprintln!("run folder: {}", run_folder.display());
    if report.state != RunState::Succeeded {
        std::process::exit(1);
    }
    Ok(())
}
