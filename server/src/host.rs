//! What can be told about the machine the server runs on.

#[cfg(windows)]
pub async fn count_revit_processes() -> Option<usize> {
    let output = tokio::process::Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq Revit.exe", "/FO", "CSV", "/NH"])
        .output()
        .await
        .ok()?;
    let listed = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|line| line.starts_with("\"Revit.exe\""))
        .count();
    output.status.success().then_some(listed)
}

/// Whether the Revit with this process id is still running, or `None` if that cannot be told.
#[cfg(windows)]
pub async fn revit_is_running(pid: u32) -> Option<bool> {
    let output = tokio::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
        .output()
        .await
        .ok()?;
    let listed = String::from_utf8_lossy(&output.stdout)
        .lines()
        .any(|line| line.starts_with("\"Revit.exe\""));
    output.status.success().then_some(listed)
}

#[cfg(not(windows))]
pub async fn revit_is_running(_pid: u32) -> Option<bool> {
    None
}

#[cfg(not(windows))]
pub async fn count_revit_processes() -> Option<usize> {
    None
}
