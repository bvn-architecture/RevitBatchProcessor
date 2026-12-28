//! A cloud model is named by a line of RBP's file lists, not by a path:
//! `<Revit version> <project id> <model id> [region]`, separated by spaces. Any columns after
//! a tab are handed by RBP to the scripts.

use std::path::Path;

/// What RBP knows; it takes any other for `US` without saying so.
const REGIONS: [&str; 3] = ["US", "EU", "AUS"];

fn first_column(line: &str) -> Vec<&str> {
    line.split('\t')
        .next()
        .unwrap_or("")
        .split_whitespace()
        .collect()
}

fn is_id(text: &str) -> bool {
    let text = text.trim_start_matches('{').trim_end_matches('}');
    let parts: Vec<&str> = text.split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12])
        && parts
            .iter()
            .all(|p| p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Whether a line is meant as a cloud model, rightly written or not.
pub fn is_cloud(line: &Path) -> bool {
    let line = line.to_string_lossy();
    let words = first_column(&line);
    // no path, and at least the two ids
    words.iter().filter(|w| is_id(w)).count() >= 2 && !words.iter().any(|w| w.contains(['\\', '/']))
}

/// Why RBP would not open the model a cloud line means, or would open another.
pub fn mistake(line: &str) -> Option<String> {
    let words = first_column(line);
    let version = |w: &str| w.len() == 4 && w.chars().all(|c| c.is_ascii_digit());
    let right =
        matches!(words.len(), 3 | 4) && version(words[0]) && is_id(words[1]) && is_id(words[2]);
    if !right {
        return Some(format!(
            "a cloud model is written `<Revit version> <project id> <model id> [region]`: {line}"
        ));
    }
    match words.get(3) {
        Some(region) if !REGIONS.iter().any(|r| r.eq_ignore_ascii_case(region)) => Some(format!(
            "unknown region `{region}` (known: {}): {line}",
            REGIONS.join(", ")
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "75b6464c-ba0f-4529-b049-0de9e473c2d6";
    const B: &str = "0d54b8cc-3837-4df2-8c8e-0a94f4828868";

    #[test]
    fn tells_cloud_lines_from_paths() {
        assert!(is_cloud(Path::new(&format!("2026 {A} {B} AUS\tTower"))));
        assert!(is_cloud(Path::new(&format!("{A} {B}"))));
        assert!(!is_cloud(Path::new(&format!(r"C:\jobs\{A} {B}\model.rvt"))));
        assert!(!is_cloud(Path::new("model.rvt")));
    }

    #[test]
    fn finds_what_rbp_would_misread() {
        assert_eq!(mistake(&format!("2026 {A} {B}")), None);
        assert_eq!(mistake(&format!("2026 {A} {B} eu\tname")), None);
        assert!(mistake(&format!("2026 {A} {B} UK"))
            .unwrap()
            .contains("region"));
        // without a version RBP reads the project id as one
        assert!(mistake(&format!("{A} {B} US")).is_some());
    }
}
