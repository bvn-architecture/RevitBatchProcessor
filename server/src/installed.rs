//! The server as the installer's shortcuts start it: where its settings are, and writing them
//! the first time.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{json, Value};

/// The folder under `%LOCALAPPDATA%` for settings, projects, run history and the token.
const HOME: &str = "RbpTaskServer";

/// What an environment variable holds, passed in so that tests can stand in for the machine.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<OsString>;

pub fn home(env: Env) -> Result<PathBuf> {
    let local = env("LOCALAPPDATA").context("LOCALAPPDATA is not set")?;
    Ok(PathBuf::from(local).join(HOME))
}

/// The settings file, written from what is found on this machine if there is none yet.
pub fn settings_file(env: Env) -> Result<PathBuf> {
    let home = home(env)?;
    let file = home.join("server.json");
    if !file.exists() {
        std::fs::create_dir_all(home.join("projects"))?;
        let settings = serde_json::to_string_pretty(&first_settings(env, &home)?)?;
        std::fs::write(&file, settings)
            .with_context(|| format!("cannot write {}", file.display()))?;
        println!("Wrote {}", file.display());
    }
    Ok(file)
}

fn first_settings(env: Env, home: &Path) -> Result<Value> {
    let under = |variable: &str, rest: &[&str]| {
        env(variable).map(|folder| {
            rest.iter()
                .fold(PathBuf::from(folder), |path, part| path.join(part))
        })
    };
    let first = |paths: Vec<Option<PathBuf>>| paths.into_iter().flatten().find(|p| p.is_file());

    let batchrvt = first(vec![
        under("LOCALAPPDATA", &["RevitBatchProcessor", "BatchRvt.exe"]),
        under("ProgramFiles", &["RevitBatchProcessor", "BatchRvt.exe"]),
        under(
            "ProgramFiles",
            &["BVN", "RevitBatchProcessor", "BatchRvt.exe"],
        ),
    ])
    .context("Revit Batch Processor was not found. Install it, then start the server again.")?;

    let library = library(home)?;
    let mut settings = json!({
        "batchrvt": batchrvt,
        "viewer": false,
        "listen": "127.0.0.1:8740",
        // watching needs no token, also from the local network once `listen` allows it
        "open_view": true,
        "data": "data",
        "library": library,
        "projects": "projects",
    });
    // for the scripts which run outside Revit
    if let Some(python) = first(vec![
        under("ProgramFiles", &["IronPython 3.4", "ipy.exe"]),
        under("ProgramFiles(x86)", &["IronPython 2.7", "ipy.exe"]),
    ]) {
        settings["python"] = json!(python);
    }
    // SampleCodeRevitBatchProcessor keeps duHast three folders above its server library
    if let Some(shared) = library.ancestors().nth(3).map(|root| root.join("src")) {
        if shared.join("duHast").is_dir() {
            settings["libraries"] = json!({ "2026": [shared] });
        }
    }
    Ok(settings)
}

/// The folder chosen in Setup, which leaves it in `library.txt`; otherwise an empty one.
fn library(home: &Path) -> Result<PathBuf> {
    let chosen = std::fs::read_to_string(home.join("library.txt")).unwrap_or_default();
    let chosen = chosen.trim_start_matches('\u{feff}').trim();
    if !chosen.is_empty() && Path::new(chosen).is_dir() {
        return Ok(PathBuf::from(chosen));
    }
    let own = home.join("library");
    for folder in ["_tasks", "_chains"] {
        std::fs::create_dir_all(own.join(folder))?;
    }
    Ok(own)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A machine with everything under one folder.
    fn machine(root: &Path) -> impl Fn(&str) -> Option<OsString> + '_ {
        |variable| Some(root.join(variable).into_os_string())
    }

    fn file(path: PathBuf) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }

    fn read(path: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn rbp_is_needed() {
        let root = tempfile::tempdir().unwrap();
        let refused = settings_file(&machine(root.path())).unwrap_err();
        assert!(refused.to_string().contains("Batch Processor"));
    }

    #[test]
    fn the_first_start_writes_what_it_finds_and_the_next_leaves_it() {
        let root = tempfile::tempdir().unwrap();
        let env = machine(root.path());
        file(
            root.path()
                .join("LOCALAPPDATA/RevitBatchProcessor/BatchRvt.exe"),
        );
        let library = root.path().join("sample/Samples/Flows/Server");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::create_dir_all(root.path().join("sample/src/duHast")).unwrap();
        let home = home(&env).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(
            home.join("library.txt"),
            format!("\u{feff}{}\r\n", library.display()),
        )
        .unwrap();

        let settings = settings_file(&env).unwrap();
        let written = read(&settings);
        assert_eq!(written["library"], json!(library));
        assert_eq!(
            written["libraries"]["2026"][0],
            json!(root.path().join("sample").join("src"))
        );
        assert!(written.get("python").is_none());

        std::fs::write(&settings, "{}").unwrap();
        settings_file(&env).unwrap();
        assert_eq!(read(&settings), json!({}));
    }

    #[test]
    fn without_a_chosen_library_an_empty_one_is_made() {
        let root = tempfile::tempdir().unwrap();
        let env = machine(root.path());
        file(
            root.path()
                .join("ProgramFiles/RevitBatchProcessor/BatchRvt.exe"),
        );
        let written = read(&settings_file(&env).unwrap());
        let library = home(&env).unwrap().join("library");
        assert_eq!(written["library"], json!(library));
        assert!(library.join("_tasks").is_dir());
    }
}
