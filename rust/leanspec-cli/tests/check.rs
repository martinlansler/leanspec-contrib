//! E2E Tests: check command
//!
//! Shared spec numbers are an error (so CI can gate on them); gaps are only
//! reported.

mod common;
use common::*;
use std::path::Path;

fn write_spec(cwd: &Path, rel_dir: &str, status: &str) {
    let dir = cwd.join("specs").join(rel_dir);
    std::fs::create_dir_all(&dir).unwrap();
    write_file(
        &dir.join("README.md"),
        &format!("---\nstatus: {status}\ncreated: '2025-01-01'\n---\n\n# Example\n"),
    );
}

#[test]
fn test_check_passes_without_shared_numbers_and_reports_gaps() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "001-example-feature", "planned");
    write_spec(cwd, "003-foo", "planned");

    let result = exec_cli(&["check"], cwd);
    assert!(result.success, "{}\n{}", result.stdout, result.stderr);
    assert!(result.stdout.contains("No sequence conflicts found"));
    assert!(
        result.stdout.contains("1 gaps in sequence: 2"),
        "{}",
        result.stdout
    );
}

#[test]
fn test_check_fails_on_shared_number() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "018-foo", "planned");
    write_spec(cwd, "018-bar", "planned");

    let result = exec_cli(&["check"], cwd);
    assert!(!result.success, "{}", result.stdout);
    assert!(
        result.stdout.contains("Number 18: 2 specs"),
        "{}",
        result.stdout
    );
    assert!(result.stdout.contains("- 018-bar"));
    assert!(result.stdout.contains("- 018-foo"));
    assert!(result.stderr.contains("Sequence conflicts found"));
}

#[test]
fn test_check_counts_archived_specs() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "018-foo", "planned");
    write_spec(cwd, "018-bar", "archived");

    let result = exec_cli(&["check"], cwd);
    assert!(!result.success, "{}", result.stdout);
    assert!(
        result.stdout.contains("Number 18: 2 specs"),
        "{}",
        result.stdout
    );
}

#[test]
fn test_check_json_reports_conflicts_and_fails() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "001-example-feature", "planned");
    write_spec(cwd, "003-foo", "planned");
    write_spec(cwd, "003-bar", "planned");

    let result = exec_cli(&["-o", "json", "check"], cwd);
    assert!(!result.success, "{}", result.stdout);
    let json: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(json["total_specs"], 3);
    assert_eq!(json["max_number"], 3);
    assert_eq!(
        json["conflicts"],
        serde_json::json!([{ "number": 3, "specs": ["003-bar", "003-foo"] }])
    );
    assert_eq!(json["gaps"], serde_json::json!([2]));
    assert_eq!(json["has_issues"], true);
}

#[test]
fn test_check_json_with_only_gaps_succeeds() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "001-example-feature", "planned");
    write_spec(cwd, "003-foo", "planned");

    let result = exec_cli(&["-o", "json", "check"], cwd);
    assert!(result.success, "{}\n{}", result.stdout, result.stderr);
    let json: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(json["conflicts"], serde_json::json!([]));
    assert_eq!(json["gaps"], serde_json::json!([2]));
    assert_eq!(json["has_issues"], true);
}

#[test]
fn test_check_fix_only_previews_renames() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "018-foo", "planned");
    write_spec(cwd, "018-bar", "planned");

    let result = exec_cli(&["check", "--fix"], cwd);
    assert!(!result.success);
    assert!(
        result.stdout.contains("Would rename: 018-foo → 019-foo"),
        "{}",
        result.stdout
    );
    assert!(dir_exists(&cwd.join("specs/018-foo")));
    assert!(!dir_exists(&cwd.join("specs/019-foo")));
}
