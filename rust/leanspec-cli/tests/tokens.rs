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
    // In spec-number order, as the loader lists them.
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

#[test]
fn test_tokens_file_inside_a_spec_folder_is_counted_as_that_file() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "my-spec");
    write_file(
        &cwd.join("specs/001-my-spec/DESIGN.md"),
        "# Design\n\nShort.\n",
    );

    let design = exec_cli(
        &["-o", "json", "tokens", "specs/001-my-spec/DESIGN.md"],
        cwd,
    );
    assert!(design.success, "{}", design.stderr);
    let json: serde_json::Value = serde_json::from_str(&design.stdout).unwrap();
    assert_eq!(json["path"], "specs/001-my-spec/DESIGN.md");
    assert!(json.get("frontmatter").is_none(), "{}", design.stdout);

    // The spec's own README still gets the spec breakdown.
    let readme = exec_cli(
        &["-o", "json", "tokens", "specs/001-my-spec/README.md"],
        cwd,
    );
    assert!(readme.success, "{}", readme.stderr);
    let json: serde_json::Value = serde_json::from_str(&readme.stdout).unwrap();
    assert_eq!(json["path"], "001-my-spec");
    assert!(json["frontmatter"].as_u64().unwrap() > 0);
}

#[test]
fn test_tokens_file_with_bad_frontmatter_in_a_spec_folder_is_still_counted() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    let dir = cwd.join("specs/005-x");
    std::fs::create_dir_all(&dir).unwrap();
    write_file(
        &dir.join("README.md"),
        "---\nstatus: [unclosed\n---\n\n# X\n",
    );

    let result = exec_cli(&["tokens", "specs/005-x/README.md"], cwd);
    assert!(result.success, "{}", result.stderr);
    assert!(result.stdout.contains("README.md"), "{}", result.stdout);
}

#[test]
fn test_tokens_ambiguous_number_is_reported() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    for name in ["018-foo", "018-bar"] {
        let dir = cwd.join("specs").join(name);
        std::fs::create_dir_all(&dir).unwrap();
        write_file(
            &dir.join("README.md"),
            "---\nstatus: planned\ncreated: '2025-01-01'\n---\n\n# X\n",
        );
    }

    let result = exec_cli(&["tokens", "18"], cwd);
    assert!(!result.success);
    assert!(
        !result.stderr.contains("File or spec not found"),
        "{}",
        result.stderr
    );
    assert!(
        result.stderr.contains("018-bar") && result.stderr.contains("018-foo"),
        "{}",
        result.stderr
    );
}

/// Append about `tokens` tokens of body text to a spec's README. The filler
/// is about one token per word, so `tokens / 5` five-word phrases.
fn grow_spec(cwd: &std::path::Path, id: &str, tokens: usize) {
    let path = cwd.join("specs").join(id).join("README.md");
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str(&"lorem ipsum dolor sit amet ".repeat(tokens / 5));
    std::fs::write(&path, text).unwrap();
}

#[test]
fn test_tokens_all_specs_names_the_specs_to_split() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "small");
    create_spec(cwd, "medium");
    create_spec(cwd, "big");
    create_spec(cwd, "old-big");
    grow_spec(cwd, "002-medium", 4000);
    grow_spec(cwd, "003-big", 6000);
    grow_spec(cwd, "004-old-big", 6000);
    assert!(archive_spec(cwd, "004-old-big").success);

    let result = exec_cli(&["tokens"], cwd);
    assert!(result.success, "{}", result.stderr);
    let out = &result.stdout;
    assert!(
        out.contains("2 specs over the recommended size of 3500 tokens:"),
        "{out}"
    );
    // Largest first, each with its status.
    let big = out.find("003-big: ").expect(out);
    let medium = out.find("002-medium: ").expect(out);
    assert!(big < medium, "{out}");
    assert!(
        out[big..].lines().next().unwrap().contains("Must split"),
        "{out}"
    );
    assert!(
        out[medium..]
            .lines()
            .next()
            .unwrap()
            .contains("Consider splitting"),
        "{out}"
    );
    assert!(!out.contains("001-small: "), "{out}");
    // Archived specs count toward the total but get no advice.
    assert!(!out.contains("004-old-big: "), "{out}");
    assert!(
        result.stdout.contains("tokens across 4 specs"),
        "{}",
        result.stdout
    );
    // The per-spec advice is not applied to the project total.
    assert!(
        !result.stdout.contains("This spec is too large"),
        "{}",
        result.stdout
    );
}

#[test]
fn test_tokens_all_specs_large_total_of_small_specs_gives_no_advice() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    // Each spec is well under the limit, but together they pass it.
    for name in ["a", "b", "c", "d"] {
        create_spec(cwd, name);
    }
    for id in ["001-a", "002-b", "003-c", "004-d"] {
        grow_spec(cwd, id, 1500);
    }

    let json = exec_cli(&["-o", "json", "tokens"], cwd);
    let json: serde_json::Value = serde_json::from_str(&json.stdout).unwrap();
    assert!(json["total"].as_u64().unwrap() > 5000, "{json}");
    for spec in json["specs"].as_array().unwrap() {
        assert!(spec["tokens"].as_u64().unwrap() < 3500, "{json}");
    }

    let result = exec_cli(&["tokens"], cwd);
    assert!(result.success, "{}", result.stderr);
    assert!(!result.stdout.contains("💡"), "{}", result.stdout);
}

#[test]
fn test_tokens_empty_project_json_has_count() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);

    let result = exec_cli(&["-o", "json", "tokens"], cwd);
    assert!(result.success, "{}", result.stderr);
    let json: serde_json::Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(
        json,
        serde_json::json!({ "total": 0, "count": 0, "specs": [] })
    );
}

#[test]
fn test_tokens_all_specs_single_spec_is_singular() {
    let ctx = TestContext::new();
    let cwd = ctx.path();

    init_project(cwd, true);
    create_spec(cwd, "only");

    let result = exec_cli(&["tokens"], cwd);
    assert!(result.success, "{}", result.stderr);
    assert!(
        result.stdout.contains("tokens across 1 spec\n"),
        "{}",
        result.stdout
    );
}
