//! Which Revit Batch Processor the server runs, for the heading of the web pages.

use std::path::Path;
use std::sync::Arc;

use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};

use super::Server;

/// The version written into a Windows program: its fixed version block, which starts with a
/// known number and holds the version as four 16 bit parts.
fn file_version(program: &[u8]) -> Option<String> {
    let start = program
        .windows(4)
        .position(|bytes| bytes == 0xFEEF_04BD_u32.to_le_bytes())?;
    let part = |at: usize| {
        let bytes = program.get(start + at..start + at + 2)?;
        Some(u16::from_le_bytes([bytes[0], bytes[1]]))
    };
    // the high half of each 32 bit word comes second
    Some(format!("{}.{}.{}", part(10)?, part(8)?, part(14)?))
}

fn version_of(program: &Path) -> Option<String> {
    file_version(&std::fs::read(program).ok()?)
}

/// Read each time, so that an upgrade shows without restarting the server.
async fn about(State(server): State<Arc<Server>>) -> Json<Value> {
    Json(json!({ "rbp_version": version_of(&server.settings.runner.batchrvt) }))
}

pub(super) fn routes() -> Router<Arc<Server>> {
    Router::new().route("/about", get(about))
}

#[cfg(test)]
mod tests {
    use super::file_version;

    #[test]
    fn the_version_is_read_from_a_programs_version_block() {
        let mut program = b"MZ other things".to_vec();
        for word in [0xFEEF_04BD_u32, 0x0001_0000, 0x0001_000D, 0x0002_0000] {
            program.extend(word.to_le_bytes());
        }
        assert_eq!(file_version(&program).as_deref(), Some("1.13.2"));
        assert_eq!(file_version(b"not a program"), None);
    }
}
