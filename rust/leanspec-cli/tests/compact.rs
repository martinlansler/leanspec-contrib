//! E2E Tests: compact command

mod common;
use common::*;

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

#[test]
fn test_compact_by_number_never_matches_a_longer_number() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    // Only 188 exists, so the result cannot depend on directory order:
    // "18" and "8" must not resolve to it.
    init_project(cwd, true);
    write_spec(cwd, "188-bar", "Bar Spec");
    let bar = cwd.join("specs/188-bar/README.md");
    let bar_before = std::fs::read_to_string(&bar).unwrap();

    for query in ["18", "8"] {
        let result = exec_cli(&["compact", query, "--remove", "8-8"], cwd);
        assert!(!result.success, "compact {query} should fail");
    }
    assert_eq!(std::fs::read_to_string(&bar).unwrap(), bar_before);
}
