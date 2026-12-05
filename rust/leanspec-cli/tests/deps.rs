//! E2E Tests: deps command
//!
//! Upstream is what a spec depends on, downstream is what depends on it.

mod common;
use common::*;
use std::path::Path;

fn write_spec(cwd: &Path, name: &str, status: &str, depends_on: &[&str]) {
    let dir = cwd.join("specs").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let deps = if depends_on.is_empty() {
        String::new()
    } else {
        let items: String = depends_on.iter().map(|d| format!("  - '{d}'\n")).collect();
        format!("depends_on:\n{items}")
    };
    write_file(
        &dir.join("README.md"),
        &format!("---\nstatus: {status}\ncreated: '2025-01-01'\n{deps}---\n\n# {name}\n"),
    );
}

fn json_ids(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["path"].as_str().unwrap().to_string())
        .collect()
}

fn deps_json(cwd: &Path, args: &[&str]) -> serde_json::Value {
    let mut all = vec!["-o", "json", "deps"];
    all.extend_from_slice(args);
    let result = exec_cli(&all, cwd);
    assert!(result.success, "{}\n{}", result.stdout, result.stderr);
    serde_json::from_str(&result.stdout).unwrap()
}

#[test]
fn test_deps_shows_upstream_and_downstream() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "001-example-feature", "complete", &[]);
    write_spec(cwd, "002-foo", "in-progress", &["001-example-feature"]);
    write_spec(cwd, "003-bar", "planned", &["002-foo"]);

    let result = exec_cli(&["deps", "2"], cwd);
    assert!(result.success, "{}", result.stderr);
    assert!(result.stdout.contains("Dependency graph for 002-foo"));
    let (up, down) = result.stdout.split_once("Downstream").unwrap();
    assert!(up.contains("✅ 001-example-feature"), "{}", result.stdout);
    assert!(down.contains("📅 003-bar"), "{}", result.stdout);

    let json = deps_json(cwd, &["002-foo"]);
    assert_eq!(json["spec"]["path"], "002-foo");
    assert_eq!(json["spec"]["status"], "in-progress");
    assert_eq!(json["depth"], 3);
    assert_eq!(json_ids(&json["upstream"]), ["001-example-feature"]);
    assert_eq!(json_ids(&json["downstream"]), ["003-bar"]);
}

#[test]
fn test_deps_follows_bare_number_links() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "018-foo", "planned", &[]);
    write_spec(cwd, "188-bar", "planned", &["18"]);

    let json = deps_json(cwd, &["18"]);
    assert_eq!(json_ids(&json["downstream"]), ["188-bar"]);
    let json = deps_json(cwd, &["188"]);
    assert_eq!(json_ids(&json["upstream"]), ["018-foo"]);
}

#[test]
fn test_deps_ignores_bare_number_shared_by_several_specs() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "020-a", "planned", &[]);
    write_spec(cwd, "020-b", "planned", &[]);
    write_spec(cwd, "021-c", "planned", &["20"]);

    let json = deps_json(cwd, &["021-c"]);
    assert_eq!(json_ids(&json["upstream"]), Vec::<String>::new());
    let json = deps_json(cwd, &["020-a"]);
    assert_eq!(json_ids(&json["downstream"]), Vec::<String>::new());
}

#[test]
fn test_deps_depth_counts_the_shortest_path() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    // 005 → 001 → 002 → 003, and 005 → 002 directly.
    write_spec(cwd, "003-z", "planned", &[]);
    write_spec(cwd, "002-y", "planned", &["003-z"]);
    write_spec(cwd, "001-x", "planned", &["002-y"]);
    write_spec(cwd, "005-root", "planned", &["001-x", "002-y"]);

    let json = deps_json(cwd, &["005-root", "--depth", "1"]);
    assert_eq!(json_ids(&json["upstream"]), ["001-x", "002-y"]);
    // 003-z is two steps away through 002-y, even though the walk also
    // reaches 002-y through 001-x.
    let json = deps_json(cwd, &["005-root", "--depth", "2"]);
    assert_eq!(json_ids(&json["upstream"]), ["001-x", "002-y", "003-z"]);
}

#[test]
fn test_deps_direction_flags() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "001-example-feature", "planned", &[]);
    write_spec(cwd, "002-foo", "planned", &["001-example-feature"]);
    write_spec(cwd, "003-bar", "planned", &["002-foo"]);

    let up = exec_cli(&["deps", "2", "--upstream"], cwd);
    assert!(up.success, "{}", up.stderr);
    assert!(up.stdout.contains("001-example-feature"), "{}", up.stdout);
    assert!(!up.stdout.contains("Downstream"));
    let json = deps_json(cwd, &["2", "--upstream"]);
    assert_eq!(json_ids(&json["upstream"]), ["001-example-feature"]);
    assert_eq!(json_ids(&json["downstream"]), Vec::<String>::new());

    let down = exec_cli(&["deps", "2", "--downstream"], cwd);
    assert!(down.success, "{}", down.stderr);
    assert!(down.stdout.contains("003-bar"), "{}", down.stdout);
    assert!(!down.stdout.contains("Upstream"));
    let json = deps_json(cwd, &["2", "--downstream"]);
    assert_eq!(json_ids(&json["upstream"]), Vec::<String>::new());
    assert_eq!(json_ids(&json["downstream"]), ["003-bar"]);

    let both = exec_cli(&["deps", "2", "--upstream", "--downstream"], cwd);
    assert!(!both.success);
    assert!(
        both.stderr.contains("cannot be used with"),
        "{}",
        both.stderr
    );
}

#[test]
fn test_deps_includes_archived_specs() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "001-example-feature", "archived", &[]);
    write_spec(cwd, "002-foo", "planned", &["001-example-feature"]);

    let json = deps_json(cwd, &["2"]);
    assert_eq!(json_ids(&json["upstream"]), ["001-example-feature"]);
}

#[test]
fn test_deps_unknown_spec_fails() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);

    let result = exec_cli(&["deps", "999"], cwd);
    assert!(!result.success);
    assert!(
        result.stderr.contains("not found") && result.stderr.contains("999"),
        "{}",
        result.stderr
    );
    assert!(!result.stderr.contains("not yet migrated"));
}
