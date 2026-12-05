//! E2E Tests: view command
//!
//! Tests viewing spec content:
//! - View by full name
//! - View by number
//! - View raw markdown
//! - Nonexistent spec

mod common;
use common::*;

#[test]
fn test_view_by_full_name() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec_with_options(cwd, "my-feature", &[("title", "My Amazing Feature")]);

    let result = view_spec(cwd, "001-my-feature");
    assert!(result.success);
    // Should show spec content
    assert!(result.stdout.contains("my-feature") || result.stdout.contains("My Amazing Feature"));
}

#[test]
fn test_view_by_number() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "authentication-system");

    let result = view_spec(cwd, "001");
    assert!(result.success);
    assert!(result.stdout.contains("authentication"));
}

#[test]
fn test_view_raw_markdown() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "my-spec");

    let result = exec_cli(&["view", "001-my-spec", "--raw"], cwd);
    assert!(result.success);
    // Raw output should contain frontmatter delimiters
    assert!(result.stdout.contains("---") || result.stdout.contains("status"));
}

#[test]
fn test_view_nonexistent_spec() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);

    let result = view_spec(cwd, "999-nonexistent");
    assert!(!result.success);
}

#[test]
fn test_view_shows_frontmatter_fields() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec_with_options(
        cwd,
        "detailed-spec",
        &[("priority", "high"), ("tags", "api,v2")],
    );

    let result = view_spec(cwd, "001-detailed-spec");
    assert!(result.success);
    // View should show metadata
    let stdout_lower = result.stdout.to_lowercase();
    assert!(stdout_lower.contains("high") || stdout_lower.contains("priority"));
}

/// Write a minimal markdown spec straight to disk.
fn write_spec(cwd: &std::path::Path, dir: &str, title: &str) {
    let spec_dir = cwd.join("specs").join(dir);
    std::fs::create_dir_all(&spec_dir).unwrap();
    std::fs::write(
        spec_dir.join("README.md"),
        format!("---\nstatus: planned\ncreated: '2026-01-01'\n---\n\n# {title}\n\nLine one.\nLine two.\n"),
    )
    .unwrap();
}

#[test]
fn test_view_by_number_does_not_match_longer_numbers() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    write_spec(cwd, "018-foo", "Foo Spec");
    write_spec(cwd, "188-bar", "Bar Spec");

    let result = view_spec(cwd, "18");
    assert!(result.success, "{}", result.stderr);
    assert!(result.stdout.contains("Foo Spec"), "{}", result.stdout);
    assert!(!result.stdout.contains("Bar Spec"), "{}", result.stdout);

    // "8" is a substring of both numbers but is neither spec.
    assert!(!view_spec(cwd, "8").success);
}

#[test]
fn test_compact_by_number_edits_only_the_exact_spec() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    write_spec(cwd, "018-foo", "Foo Spec");
    write_spec(cwd, "188-bar", "Bar Spec");
    let bar = cwd.join("specs/188-bar/README.md");
    let bar_before = std::fs::read_to_string(&bar).unwrap();

    let result = exec_cli(&["compact", "18", "--remove", "8-8"], cwd);
    assert!(result.success, "{}", result.stderr);

    assert_eq!(std::fs::read_to_string(&bar).unwrap(), bar_before);
    let foo = std::fs::read_to_string(cwd.join("specs/018-foo/README.md")).unwrap();
    assert!(!foo.contains("Line one."), "{foo}");
}
