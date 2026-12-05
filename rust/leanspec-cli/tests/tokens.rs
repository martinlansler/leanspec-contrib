//! E2E Tests: tokens command
//!
//! Tests token counting functionality.

mod common;
use common::*;

#[test]
fn test_tokens_single_spec() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "my-spec");

    let result = exec_cli(&["tokens", "001-my-spec"], cwd);
    assert!(result.success);
    // Should show token count
    let stdout_lower = result.stdout.to_lowercase();
    assert!(stdout_lower.contains("token") || result.stdout.chars().any(|c| c.is_ascii_digit()));
}

#[test]
fn test_tokens_all_specs() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "spec-one");
    create_spec(cwd, "spec-two");
    create_spec(cwd, "spec-three");

    let result = exec_cli(&["tokens"], cwd);
    assert!(result.success, "{}", result.stderr);
    assert!(
        result.stdout.contains("tokens across 3 specs"),
        "{}",
        result.stdout
    );
}

#[test]
fn test_tokens_verbose() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "my-spec");

    let result = exec_cli(&["tokens", "001-my-spec", "--verbose"], cwd);
    assert!(result.success, "{}", result.stderr);
    assert!(result.stdout.contains("001-my-spec"), "{}", result.stdout);
    assert!(result.stdout.contains("Frontmatter:"), "{}", result.stdout);
    assert!(result.stdout.contains("Content:"), "{}", result.stdout);
}

#[test]
fn test_tokens_nonexistent_spec() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);

    let result = exec_cli(&["tokens", "999-nonexistent"], cwd);
    assert!(!result.success);
    assert!(
        result
            .stderr
            .contains("File or spec not found: 999-nonexistent"),
        "{}",
        result.stderr
    );
}

#[test]
fn test_tokens_empty_project() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);

    let result = exec_cli(&["tokens"], cwd);
    assert!(result.success, "{}", result.stderr);
    assert!(
        result.stdout.contains("No specs found"),
        "{}",
        result.stdout
    );
}

#[test]
fn test_tokens_by_number() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "my-spec");

    let result = exec_cli(&["-o", "json", "tokens", "001"], cwd);
    assert!(result.success, "{}", result.stderr);
    let json: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(json["path"], "001-my-spec");
    let total = json["total"].as_u64().unwrap();
    assert!(total > 0);
    assert!(json["frontmatter"].as_u64().unwrap() > 0);
    assert!(json["content"].as_u64().unwrap() > 0);
}

#[test]
fn test_tokens_all_specs_json_includes_archived() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "spec-one");
    create_spec(cwd, "spec-two");
    assert!(archive_spec(cwd, "001-spec-one").success);

    let result = exec_cli(&["-o", "json", "tokens"], cwd);
    assert!(result.success, "{}", result.stderr);
    let json: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(json["count"], 2);
    let specs = json["specs"].as_array().unwrap();
    let ids: Vec<&str> = specs.iter().map(|s| s["path"].as_str().unwrap()).collect();
    assert_eq!(ids, ["001-spec-one", "002-spec-two"]);
    let sum: u64 = specs.iter().map(|s| s["tokens"].as_u64().unwrap()).sum();
    assert_eq!(json["total"].as_u64().unwrap(), sum);
}

#[test]
fn test_tokens_counts_a_plain_file() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    write_file(&cwd.join("notes.md"), "# Notes\n\nSome words to count.\n");

    let result = exec_cli(&["-o", "json", "tokens", "notes.md"], cwd);
    assert!(result.success, "{}", result.stderr);
    let json: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(json["path"], "notes.md");
    assert!(json["total"].as_u64().unwrap() > 0);
}
