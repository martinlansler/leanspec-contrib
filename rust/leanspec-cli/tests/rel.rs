//! E2E Tests: rel command
//!
//! Hierarchy (`parent`) and dependency (`depends_on`) links, edited through
//! the adapter. Targets must exist; cycles and mixing hierarchy with
//! dependency for one pair are refused.

mod common;
use common::*;
use std::path::Path;

fn setup(cwd: &Path) {
    init_project(cwd, true);
    for name in ["database", "api", "frontend"] {
        assert!(create_spec(cwd, name).success);
    }
}

fn frontmatter(cwd: &Path, spec: &str) -> std::collections::HashMap<String, serde_yaml::Value> {
    parse_frontmatter(&read_file(&cwd.join("specs").join(spec).join("README.md")))
}

fn deps_of(cwd: &Path, spec: &str) -> Vec<String> {
    match frontmatter(cwd, spec).get("depends_on") {
        Some(serde_yaml::Value::Sequence(items)) => items
            .iter()
            .map(|v| v.as_str().unwrap().to_string())
            .collect(),
        _ => Vec::new(),
    }
}

fn parent_of(cwd: &Path, spec: &str) -> Option<String> {
    frontmatter(cwd, spec)
        .get("parent")
        .and_then(|v| v.as_str())
        .map(String::from)
}

fn rel(cwd: &Path, args: &[&str]) -> ExecResult {
    let mut all = vec!["rel"];
    all.extend_from_slice(args);
    exec_cli(&all, cwd)
}

#[test]
fn test_rel_add_depends_on_stores_full_ids() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);

    let result = rel(cwd, &["add", "3", "--depends-on", "1", "002-api"]);
    assert!(result.success, "{}", result.stderr);
    assert_eq!(deps_of(cwd, "003-frontend"), ["001-database", "002-api"]);

    // Adding an existing dependency again, by number, changes nothing.
    assert!(rel(cwd, &["add", "3", "--depends-on", "2"]).success);
    assert_eq!(deps_of(cwd, "003-frontend"), ["001-database", "002-api"]);
}

#[test]
fn test_rel_refuses_missing_target() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);

    let result = rel(cwd, &["add", "3", "--depends-on", "99"]);
    assert!(!result.success);
    assert!(
        result.stderr.contains("Dependency spec not found: 99"),
        "{}",
        result.stderr
    );
    let result = rel(cwd, &["add", "3", "--parent", "no-such-spec"]);
    assert!(!result.success);
    assert!(result.stderr.contains("Parent spec not found"));
    let result = rel(cwd, &["add", "1", "--child", "99"]);
    assert!(!result.success);
    assert!(result.stderr.contains("Child spec not found"));
    assert!(deps_of(cwd, "003-frontend").is_empty());
}

#[test]
fn test_rel_refuses_dependency_cycle_and_self_link() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);
    assert!(rel(cwd, &["add", "2", "--depends-on", "1"]).success);
    assert!(rel(cwd, &["add", "3", "--depends-on", "2"]).success);

    let cycle = rel(cwd, &["add", "1", "--depends-on", "3"]);
    assert!(!cycle.success);
    assert!(cycle.stderr.contains("cycle"), "{}", cycle.stderr);
    assert!(deps_of(cwd, "001-database").is_empty());

    let itself = rel(cwd, &["add", "1", "--depends-on", "1"]);
    assert!(!itself.success);
    assert!(
        itself.stderr.contains("depend on itself"),
        "{}",
        itself.stderr
    );
    assert!(deps_of(cwd, "001-database").is_empty());
}

#[test]
fn test_rel_cycle_check_follows_bare_number_links() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);
    // Written by hand as a bare number, as older tools did.
    let path = cwd.join("specs/002-api/README.md");
    let content = read_file(&path).replacen("---\n", "---\ndepends_on:\n- '1'\n", 1);
    write_file(&path, &content);

    let cycle = rel(cwd, &["add", "1", "--depends-on", "2"]);
    assert!(!cycle.success, "{}", cycle.stdout);
    assert!(cycle.stderr.contains("cycle"), "{}", cycle.stderr);
}

#[test]
fn test_rel_parent_and_children() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);

    assert!(rel(cwd, &["add", "2", "--parent", "1"]).success);
    assert_eq!(parent_of(cwd, "002-api").as_deref(), Some("001-database"));
    assert!(rel(cwd, &["add", "1", "--child", "3"]).success);
    assert_eq!(
        parent_of(cwd, "003-frontend").as_deref(),
        Some("001-database")
    );

    // A parent cycle is refused.
    let cycle = rel(cwd, &["add", "1", "--parent", "2"]);
    assert!(!cycle.success);
    assert!(cycle.stderr.contains("cycle"), "{}", cycle.stderr);
    assert!(parent_of(cwd, "001-database").is_none());

    // Removing a child that belongs to another parent is refused.
    let wrong = rel(cwd, &["rm", "2", "--child", "3"]);
    assert!(!wrong.success);
    assert!(
        wrong.stderr.contains("is not a child of"),
        "{}",
        wrong.stderr
    );

    assert!(rel(cwd, &["rm", "1", "--child", "3"]).success);
    assert!(parent_of(cwd, "003-frontend").is_none());
    assert!(rel(cwd, &["rm", "2", "--parent"]).success);
    assert!(parent_of(cwd, "002-api").is_none());
}

#[test]
fn test_rel_refuses_hierarchy_and_dependency_for_one_pair() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);
    assert!(rel(cwd, &["add", "2", "--depends-on", "1"]).success);

    let as_child = rel(cwd, &["add", "1", "--child", "2"]);
    assert!(!as_child.success);
    assert!(
        as_child.stderr.contains("not both for same spec pair"),
        "{}",
        as_child.stderr
    );
    let as_parent = rel(cwd, &["add", "1", "--parent", "2"]);
    assert!(!as_parent.success);
    assert!(as_parent.stderr.contains("not both for same spec pair"));
    assert!(parent_of(cwd, "002-api").is_none());
    assert!(parent_of(cwd, "001-database").is_none());

    assert!(rel(cwd, &["add", "3", "--parent", "1"]).success);
    let dep_on_parent = rel(cwd, &["add", "3", "--depends-on", "1"]);
    assert!(!dep_on_parent.success);
    assert!(
        dep_on_parent
            .stderr
            .contains("already has hierarchy relationship"),
        "{}",
        dep_on_parent.stderr
    );
    assert!(deps_of(cwd, "003-frontend").is_empty());
    assert_eq!(deps_of(cwd, "002-api"), ["001-database"]);
}

#[test]
fn test_rel_rm_depends_on_by_number_or_dangling_text() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);
    assert!(rel(cwd, &["add", "3", "--depends-on", "1", "2"]).success);
    let path = cwd.join("specs/003-frontend/README.md");
    let content = read_file(&path).replacen("- 002-api\n", "- 002-api\n- 099-gone\n", 1);
    write_file(&path, &content);

    assert!(rel(cwd, &["rm", "3", "--depends-on", "1"]).success);
    assert!(rel(cwd, &["rm", "3", "--depends-on", "099-gone"]).success);
    assert_eq!(deps_of(cwd, "003-frontend"), ["002-api"]);
}

#[test]
fn test_rel_view_text_and_json() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);
    assert!(rel(cwd, &["add", "2", "--parent", "1"]).success);
    assert!(rel(cwd, &["add", "3", "--depends-on", "2"]).success);

    let text = rel(cwd, &["2"]);
    assert!(text.success, "{}", text.stderr);
    assert!(
        text.stdout.contains("Parent: 001-database"),
        "{}",
        text.stdout
    );
    assert!(text.stdout.contains("Required By:"));
    assert!(text.stdout.contains("003-frontend"));

    let json = exec_cli(&["-o", "json", "rel", "view", "2"], cwd);
    assert!(json.success, "{}", json.stderr);
    let v: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(v["spec"], "002-api");
    assert_eq!(v["hierarchy"]["parent"], "001-database");
    assert_eq!(v["hierarchy"]["children"], serde_json::json!([]));
    assert_eq!(v["dependencies"]["depends_on"], serde_json::json!([]));
    assert_eq!(
        v["dependencies"]["required_by"],
        serde_json::json!(["003-frontend"])
    );

    let parent = exec_cli(&["-o", "json", "rel", "1"], cwd);
    let v: serde_json::Value = serde_json::from_str(&parent.stdout).unwrap();
    assert_eq!(v["hierarchy"]["children"], serde_json::json!(["002-api"]));
}

#[test]
fn test_rel_without_changes_fails() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);
    let result = rel(cwd, &["add", "1"]);
    assert!(!result.success);
    assert!(result.stderr.contains("No relationship changes specified"));
}

#[test]
fn test_rel_parent_and_dependency_edits_keep_each_other() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);
    assert!(create_spec(cwd, "auth").success);

    assert!(rel(cwd, &["add", "3", "--depends-on", "2"]).success);
    assert!(rel(cwd, &["add", "3", "--parent", "1"]).success);
    assert_eq!(deps_of(cwd, "003-frontend"), ["002-api"]);
    assert!(rel(cwd, &["add", "3", "--depends-on", "4"]).success);
    assert_eq!(
        parent_of(cwd, "003-frontend").as_deref(),
        Some("001-database")
    );
    assert!(rel(cwd, &["rm", "3", "--parent"]).success);
    assert_eq!(deps_of(cwd, "003-frontend"), ["002-api", "004-auth"]);
    assert!(rel(cwd, &["rm", "3", "--depends-on", "2"]).success);
    assert!(parent_of(cwd, "003-frontend").is_none());
    assert_eq!(deps_of(cwd, "003-frontend"), ["004-auth"]);
}

#[test]
fn test_rel_several_children_at_once() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);

    assert!(rel(cwd, &["add", "1", "--child", "2", "003-frontend"]).success);
    assert_eq!(parent_of(cwd, "002-api").as_deref(), Some("001-database"));
    assert_eq!(
        parent_of(cwd, "003-frontend").as_deref(),
        Some("001-database")
    );
    assert!(rel(cwd, &["rm", "1", "--child", "2", "3"]).success);
    assert!(parent_of(cwd, "002-api").is_none());
    assert!(parent_of(cwd, "003-frontend").is_none());
}

#[test]
fn test_rel_rm_refuses_links_that_do_not_exist() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);
    assert!(rel(cwd, &["add", "3", "--parent", "1", "--depends-on", "2"]).success);
    let before = read_file(&cwd.join("specs/003-frontend/README.md"));

    let wrong_parent = rel(cwd, &["rm", "3", "--parent", "2"]);
    assert!(!wrong_parent.success);
    assert!(
        wrong_parent
            .stderr
            .contains("2 is not the parent of 003-frontend"),
        "{}",
        wrong_parent.stderr
    );
    let wrong_dep = rel(cwd, &["rm", "3", "--depends-on", "1"]);
    assert!(!wrong_dep.success);
    assert!(
        wrong_dep
            .stderr
            .contains("1 is not a dependency of 003-frontend"),
        "{}",
        wrong_dep.stderr
    );
    assert_eq!(read_file(&cwd.join("specs/003-frontend/README.md")), before);

    // Naming the real parent removes it.
    assert!(rel(cwd, &["rm", "3", "--parent", "1"]).success);
    assert!(parent_of(cwd, "003-frontend").is_none());
}

#[test]
fn test_rel_rejects_malformed_arguments() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);

    let unknown = rel(cwd, &["002-api", "001-database"]);
    assert!(!unknown.success);
    assert!(
        unknown.stderr.contains("Unknown action: 002-api"),
        "{}",
        unknown.stderr
    );
    let missing = rel(cwd, &["view"]);
    assert!(!missing.success);
    assert!(
        missing.stderr.contains("Spec is required"),
        "{}",
        missing.stderr
    );
}

#[test]
fn test_rel_add_writes_duplicate_dependency_once() {
    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);
    let path = cwd.join("specs/003-frontend/README.md");
    let content =
        read_file(&path).replacen("---\n", "---\ndepends_on:\n- '1'\n- 001-database\n", 1);
    write_file(&path, &content);

    assert!(rel(cwd, &["add", "3", "--depends-on", "2"]).success);
    assert_eq!(deps_of(cwd, "003-frontend"), ["001-database", "002-api"]);
}

/// When a later write fails, specs already written get their old links back.
#[cfg(unix)]
#[test]
fn test_rel_restores_links_when_a_write_fails() {
    use std::os::unix::fs::PermissionsExt;

    let ctx = TestContext::new();
    let cwd = ctx.path();
    setup(cwd);
    let spec_file = cwd.join("specs/001-database/README.md");
    let child_dir = cwd.join("specs/003-frontend");
    let before = read_file(&spec_file);

    let locked =
        |mode| std::fs::set_permissions(&child_dir, std::fs::Permissions::from_mode(mode)).unwrap();
    locked(0o555);
    // Root ignores directory permissions; then there is nothing to test.
    if std::fs::write(child_dir.join("probe"), "").is_ok() {
        locked(0o755);
        return;
    }

    let result = rel(cwd, &["add", "1", "--depends-on", "2", "--child", "3"]);
    locked(0o755);
    assert!(!result.success, "{}", result.stdout);
    assert!(
        result.stderr.contains("Failed to update 003-frontend"),
        "{}",
        result.stderr
    );
    assert!(deps_of(cwd, "001-database").is_empty());
    assert_eq!(parent_of(cwd, "003-frontend"), None);
    assert_eq!(
        frontmatter(cwd, "001-database").get("depends_on"),
        parse_frontmatter(&before).get("depends_on")
    );
}
