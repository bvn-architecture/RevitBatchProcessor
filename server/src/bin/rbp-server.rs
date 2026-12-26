//! The task server.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use rbp_server::runner::RunnerConfig;
use rbp_server::server::{router, Server, Settings};

const USAGE: &str = "usage: rbp-server --batchrvt <path to BatchRvt.exe> --scripts <folder> \
[--scripts <folder>...] [--wrapper <task_wrapper.py>] [--data <folder>] [--listen <ip:port>] \
[--viewer] [--allow-commands] [--python <ipy.exe>]";

#[tokio::main]
async fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let (mut batchrvt, mut revit_arguments) = (None, None);
    let mut script_roots = Vec::new();
    let mut allow_commands = false;
    let mut python = None;
    let mut wrapper = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/scripts/task_wrapper.py"
    ));
    let mut data_folder = PathBuf::from("rbp-data");
    let mut listen: SocketAddr = "127.0.0.1:8740".parse()?;
    while let Some(arg) = args.next() {
        let mut value = || args.next().context(USAGE);
        match arg.as_str() {
            "--batchrvt" => batchrvt = Some(PathBuf::from(value()?)),
            "--scripts" => script_roots.push(PathBuf::from(value()?)),
            "--wrapper" => wrapper = value()?.into(),
            "--data" => data_folder = value()?.into(),
            "--listen" => listen = value()?.parse().context("--listen needs ip:port")?,
            "--viewer" => revit_arguments = Some("/viewer".to_string()),
            "--allow-commands" => allow_commands = true,
            "--python" => python = Some(PathBuf::from(value()?)),
            _ => bail!("unknown option {arg}\n{USAGE}"),
        }
    }
    ensure!(!script_roots.is_empty(), USAGE);
    let runner = RunnerConfig {
        batchrvt: std::path::absolute(batchrvt.context(USAGE)?)?,
        wrapper_script: std::path::absolute(wrapper)?,
        revit_arguments,
        python,
    };
    ensure!(
        runner.batchrvt.is_file(),
        "not found: {}",
        runner.batchrvt.display()
    );
    ensure!(
        runner.wrapper_script.is_file(),
        "not found: {}",
        runner.wrapper_script.display()
    );

    if let Some(python) = &runner.python {
        ensure!(python.is_file(), "not found: {}", python.display());
    }

    // Bind first: a second server on the same port must not touch the first one's runs.
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .with_context(|| format!("cannot listen on {listen}"))?;
    std::fs::create_dir_all(&data_folder)?;
    let token = load_token(&data_folder.join("token"))?;
    let server = Server::open(Settings {
        runner,
        data_folder: std::path::absolute(&data_folder)?,
        script_roots,
        allow_commands,
        token: token.clone(),
    })?;
    let worker = tokio::spawn(server.clone().work());

    let address = listener.local_addr()?;
    println!("Task server running. Open http://{address}/#{token}");
    if !address.ip().is_loopback() {
        println!("WARNING: there is no TLS, so the token crosses the network unencrypted.");
    }
    axum::serve(listener, router(server.clone()))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    server.shut_down();
    worker.await?;
    Ok(())
}

/// The token is kept between restarts, so clients do not need updating.
fn load_token(path: &Path) -> Result<String> {
    if let Ok(token) = std::fs::read_to_string(path) {
        if !token.trim().is_empty() {
            return Ok(token.trim().to_string());
        }
    }
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(path)?, token.as_bytes())?;
    Ok(token)
}
