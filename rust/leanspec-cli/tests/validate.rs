//! E2E Tests: validate command
//!
//! Tests spec validation functionality:
//! - Single spec validation
//! - All specs validation
//! - Dependency alignment check
//! - Strict mode
//! - Warnings only mode

mod common;
use common::*;
use std::path::Path;

/// Write `specs/<name>/README.md` with the given extra frontmatter lines.
fn write_spec(cwd: &Path, name: &str, status: &str, extra: &str) {
    let dir = cwd.join("specs").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    write_file(
        &dir.join("README.md"),
        &format!(
            "---\nstatus: {status}\ncreated: '2025-01-01'\npriority: medium\n{extra}---\n\n\
             # {name}\n\n## Overview\n\nText.\n"
        ),
    );
}

#[test]
fn test_validate_valid_specs() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "valid-spec");

    let result = validate_specs(cwd);
    // Valid specs should not produce errors
    assert!(result.success, "validation should pass for valid specs");
}

#[test]
fn test_validate_multiple_specs() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "spec-one");
    create_spec(cwd, "spec-two");
    create_spec(cwd, "spec-three");

    let result = validate_specs(cwd);
    assert!(
        result.success,
        "validation should pass for multiple valid specs"
    );
}

#[test]
fn test_validate_single_spec() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "target-spec");

    let result = exec_cli(&["validate", "001-target-spec"], cwd);
    assert!(result.success, "validation of single spec should pass");
}

#[test]
fn test_validate_with_check_deps() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "base-spec");
    create_spec(cwd, "dependent-spec");
    link_specs(cwd, "002-dependent-spec", "001-base-spec");

    let result = exec_cli(&["validate", "--check-deps"], cwd);
    assert!(result.success, "{}\n{}", result.stdout, result.stderr);
    assert!(result.stdout.contains("All 2 specs passed validation"));
}

#[test]
fn test_validate_strict_mode() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "test-spec");

    let result = exec_cli(&["validate", "--strict"], cwd);
    // A freshly created spec has no warnings, so strict mode passes.
    assert!(result.success, "{}\n{}", result.stdout, result.stderr);
    assert!(result.stdout.contains("All 1 specs passed validation"));
}

#[test]
fn test_validate_warnings_only() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "test-spec");

    let result = exec_cli(&["validate", "--warnings-only"], cwd);
    // Warnings only mode should exit 0
    assert!(result.success, "warnings-only should exit 0");
}

#[test]
fn test_validate_empty_project() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);

    // No specs created - should handle gracefully
    let result = validate_specs(cwd);
    assert!(result.success, "{}", result.stderr);
    assert!(
        result.stdout.contains("All 0 specs passed validation"),
        "{}",
        result.stdout
    );
}

#[test]
fn test_validate_reports_frontmatter_error_and_exit_codes() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "001-example-feature", "planned", "");
    let dir = cwd.join("specs/002-foo");
    std::fs::create_dir_all(&dir).unwrap();
    write_file(
        &dir.join("README.md"),
        "---\nstatus: planned\ncreated: '2025-13-45'\n---\n\n# Foo\n",
    );

    let result = validate_specs(cwd);
    assert!(!result.success);
    assert!(result.stdout.contains("002-foo"), "{}", result.stdout);
    assert!(
        result.stdout.contains("Invalid created date: '2025-13-45'"),
        "{}",
        result.stdout
    );
    assert!(
        result.stderr.contains("error(s) found"),
        "{}",
        result.stderr
    );

    let lenient = exec_cli(&["validate", "--warnings-only"], cwd);
    assert!(lenient.success, "{}", lenient.stderr);

    // Validating only the good spec passes.
    assert!(exec_cli(&["validate", "1"], cwd).success);
}

#[test]
fn test_validate_check_deps_reports_missing_ambiguous_and_cycles() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(
        cwd,
        "001-example-feature",
        "planned",
        "depends_on:\n- '3'\n",
    );
    write_spec(
        cwd,
        "002-foo",
        "planned",
        "depends_on:\n- 099-gone\n- '20'\n",
    );
    // 003 → 001 by a bare number: a cycle with 001 → 3.
    write_spec(cwd, "003-bar", "planned", "depends_on:\n- '1'\n");
    write_spec(cwd, "020-a", "planned", "");
    write_spec(cwd, "020-b", "planned", "");

    let result = exec_cli(&["validate", "--check-deps"], cwd);
    assert!(!result.success);
    let out = &result.stdout;
    assert!(
        out.contains("References non-existent spec: 099-gone"),
        "{out}"
    );
    assert!(
        out.contains("Ambiguous spec number 20: matches 020-a, 020-b"),
        "{out}"
    );
    assert_eq!(
        out.matches("Circular dependency detected").count(),
        2,
        "{out}"
    );

    // Without --check-deps, dependencies are not checked.
    let plain = validate_specs(cwd);
    assert!(plain.success, "{}\n{}", plain.stdout, plain.stderr);
}

#[test]
fn test_validate_parent_checks() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "001-example-feature", "complete", "");
    write_spec(
        cwd,
        "002-foo",
        "in-progress",
        "parent: 001-example-feature\n",
    );
    write_spec(cwd, "003-bar", "planned", "parent: 099-gone\n");

    let result = validate_specs(cwd);
    assert!(result.success, "{}", result.stderr);
    let out = &result.stdout;
    assert!(
        out.contains("Parent marked complete while child specs are still active"),
        "{out}"
    );
    assert!(out.contains("Parent spec not found: 099-gone"), "{out}");

    let strict = exec_cli(&["validate", "--strict"], cwd);
    assert!(!strict.success);
    assert!(strict.stderr.contains("warning(s) found (strict mode)"));
}

#[test]
fn test_validate_json_output() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "001-example-feature", "planned", "parent: 099-gone\n");

    let result = exec_cli(&["-o", "json", "validate"], cwd);
    assert!(result.success, "{}", result.stderr);
    let json: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(json[0]["spec"], "001-example-feature");
    let issue = json[0]["errors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["category"] == "parent")
        .unwrap();
    assert_eq!(issue["severity"], "warning");
    assert_eq!(issue["message"], "Parent spec not found: 099-gone");
}

#[test]
fn test_validate_check_deps_reports_cycle_reached_from_a_spec() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(
        cwd,
        "001-example-feature",
        "planned",
        "depends_on:\n- 003-bar\n",
    );
    write_spec(
        cwd,
        "003-bar",
        "planned",
        "depends_on:\n- 001-example-feature\n",
    );
    // 004 is not on the cycle but depends on it.
    write_spec(
        cwd,
        "004-baz",
        "planned",
        "depends_on:\n- 001-example-feature\n",
    );

    let result = exec_cli(&["validate", "4", "--check-deps"], cwd);
    assert!(!result.success, "{}", result.stdout);
    assert!(
        result.stdout.contains("Circular dependency detected"),
        "{}",
        result.stdout
    );
}

#[test]
fn test_validate_reports_parent_cycle_and_self_parent() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    init_project(cwd, true);
    write_spec(cwd, "001-example-feature", "planned", "parent: 002-foo\n");
    write_spec(cwd, "002-foo", "planned", "parent: 001-example-feature\n");
    write_spec(cwd, "003-bar", "planned", "parent: '3'\n");

    let result = validate_specs(cwd);
    assert!(!result.success);
    let out = &result.stdout;
    assert_eq!(
        out.matches("Circular parent relationship detected").count(),
        2,
        "{out}"
    );
    assert!(out.contains("Spec cannot be its own parent"), "{out}");
}
