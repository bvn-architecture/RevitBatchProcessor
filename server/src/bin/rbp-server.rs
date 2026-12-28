//! The task server.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use rbp_server::project::Catalogue;
use rbp_server::runner::RunnerConfig;
use rbp_server::server::{router, Server, Settings};
use serde::Deserialize;

const USAGE: &str = "usage: rbp-server --batchrvt <path to BatchRvt.exe> --scripts <folder> \
[--scripts <folder>...] [--wrapper <task_wrapper.py>] [--data <folder>] [--listen <ip:port>] \
[--viewer] [--allow-commands] [--python <ipy.exe>]
   or: rbp-server --config <server.json>";

/// The server's settings, from a file or from the command line. Relative paths in the file
/// start in its folder.
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    batchrvt: PathBuf,
    python: Option<PathBuf>,
    viewer: bool,
    listen: SocketAddr,
    data: PathBuf,
    wrapper: PathBuf,
    /// Folders, besides the library, whose scripts can be run.
    scripts: Vec<PathBuf>,
    allow_commands: bool,
    open_view: bool,
    hosts: Vec<String>,
    /// The script library.
    library: Option<PathBuf>,
    projects: Option<PathBuf>,
    /// Defaults to `_tasks` in the library.
    tasks: Option<PathBuf>,
    /// Defaults to `_chains` in the library.
    chains: Option<PathBuf>,
    /// Flows saved from the web page. Defaults to `flows` beside the projects folder.
    flows: Option<PathBuf>,
    /// Blocks made on the web page. Defaults to `blocks` beside the projects folder.
    blocks: Option<PathBuf>,
    /// The most Revit instances at work at once, over all runs. One less than the machine's
    /// cores if absent, and never more than that.
    max_instances: Option<u32>,
    /// Seconds between starting one instance and the next, unless a task says. 60 if absent.
    instance_stagger_s: Option<u64>,
    libraries: BTreeMap<u16, Vec<PathBuf>>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            batchrvt: PathBuf::new(),
            python: None,
            chains: None,
            flows: None,
            blocks: None,
            max_instances: None,
            instance_stagger_s: None,
            viewer: false,
            listen: SocketAddr::from(([127, 0, 0, 1], 8740)),
            data: "rbp-data".into(),
            wrapper: default_wrapper(),
            scripts: Vec::new(),
            allow_commands: false,
            open_view: false,
            hosts: Vec::new(),
            library: None,
            projects: None,
            tasks: None,
            libraries: BTreeMap::new(),
        }
    }
}

/// The one installed beside the program, otherwise that of the source it was built from.
fn default_wrapper() -> PathBuf {
    let installed = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("scripts/task_wrapper.py")));
    installed
        .filter(|wrapper| wrapper.is_file())
        .unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/task_wrapper.py").into())
}

impl Config {
    fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let mut config: Config = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .with_context(|| format!("invalid settings file {}", path.display()))?;
        let base = std::path::absolute(path)?
            .parent()
            .context("the settings file has no folder")?
            .to_path_buf();
        let resolve = |p: &mut PathBuf| {
            if p.is_relative() && !p.as_os_str().is_empty() {
                *p = base.join(&*p);
            }
        };
        resolve(&mut config.batchrvt);
        resolve(&mut config.data);
        resolve(&mut config.wrapper);
        config.scripts.iter_mut().for_each(resolve);
        config.libraries.values_mut().flatten().for_each(resolve);
        [
            &mut config.python,
            &mut config.library,
            &mut config.projects,
            &mut config.tasks,
            &mut config.chains,
            &mut config.flows,
            &mut config.blocks,
        ]
        .into_iter()
        .flatten()
        .for_each(resolve);
        Ok(config)
    }

    fn from_args() -> Result<Self> {
        let mut args = std::env::args().skip(1);
        let mut config = Config::default();
        while let Some(arg) = args.next() {
            let mut value = || args.next().context(USAGE);
            match arg.as_str() {
                "--config" => return Config::load(Path::new(&value()?)),
                "--batchrvt" => config.batchrvt = value()?.into(),
                "--scripts" => config.scripts.push(value()?.into()),
                "--wrapper" => config.wrapper = value()?.into(),
                "--data" => config.data = value()?.into(),
                "--listen" => config.listen = value()?.parse().context("--listen needs ip:port")?,
                "--viewer" => config.viewer = true,
                "--allow-commands" => config.allow_commands = true,
                "--python" => config.python = Some(value()?.into()),
                _ => bail!("unknown option {arg}\n{USAGE}"),
            }
        }
        Ok(config)
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let config = Config::from_args()?;
    ensure!(!config.batchrvt.as_os_str().is_empty(), USAGE);
    let catalogue = match (config.library, config.projects) {
        (Some(library), Some(projects)) => Some(Catalogue {
            tasks: config.tasks.unwrap_or_else(|| library.join("_tasks")),
            chains: config.chains.unwrap_or_else(|| library.join("_chains")),
            flows: config
                .flows
                .unwrap_or_else(|| projects.with_file_name("flows")),
            blocks: config
                .blocks
                .unwrap_or_else(|| projects.with_file_name("blocks")),
            library,
            projects,
            libraries: config.libraries,
        }),
        (None, None) => None,
        _ => bail!("`library` and `projects` are needed together"),
    };
    ensure!(!config.scripts.is_empty() || catalogue.is_some(), USAGE);
    let runner = RunnerConfig {
        batchrvt: std::path::absolute(config.batchrvt)?,
        wrapper_script: std::path::absolute(config.wrapper)?,
        revit_arguments: config.viewer.then(|| "/viewer".to_string()),
        python: config.python,
        max_instances: places(config.max_instances, num_cpus::get_physical()),
        instance_stagger: Duration::from_secs(config.instance_stagger_s.unwrap_or(60)),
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
    let listener = tokio::net::TcpListener::bind(config.listen)
        .await
        .with_context(|| format!("cannot listen on {}", config.listen))?;
    std::fs::create_dir_all(&config.data)?;
    let token = load_token(&config.data.join("token"))?;
    let runner_places = runner.max_instances;
    let server = Server::open(Settings {
        runner,
        data_folder: std::path::absolute(&config.data)?,
        script_roots: config.scripts,
        allow_commands: config.allow_commands,
        token: token.clone(),
        catalogue,
        open_view: config.open_view,
        hosts: config.hosts,
    })?;
    println!(
        "Revit instances at once: {}, of {} cores.",
        runner_places,
        num_cpus::get_physical()
    );
    let worker = tokio::spawn(server.clone().work());

    let address = listener.local_addr()?;
    println!(
        "Task server running on {address}. Open http://localhost:{}/#{token}",
        address.port()
    );
    if !address.ip().is_loopback() {
        println!("WARNING: there is no TLS, so the token crosses the network unencrypted.");
    }
    axum::serve(
        listener,
        router(server.clone()).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async {
        let _ = tokio::signal::ctrl_c().await;
    })
    .await?;
    server.shut_down();
    worker.await?;
    Ok(())
}

/// How many Revit instances may work at once: a core is left for everything else.
fn places(wanted: Option<u32>, cores: usize) -> u32 {
    let most = u32::try_from(cores.saturating_sub(1)).unwrap_or(u32::MAX);
    wanted.unwrap_or(most).min(most).max(1)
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

#[cfg(test)]
mod tests {
    use super::places;

    #[test]
    fn a_core_is_left_free() {
        assert_eq!(places(None, 4), 3);
        assert_eq!(places(Some(8), 4), 3);
        assert_eq!(places(Some(2), 8), 2);
        assert_eq!(places(None, 1), 1);
    }
}
