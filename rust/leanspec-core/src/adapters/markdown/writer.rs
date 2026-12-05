//! Spec file writing and metadata updates

#![allow(dead_code)]

use super::loader::{LoadError, SpecLoader};
use super::types::{SpecFrontmatter, SpecPriority, SpecStatus, StatusTransition};
use chrono::Utc;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Errors that can occur during spec writing
#[derive(Debug, Error)]
pub enum WriteError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Spec not found: {0}")]
    NotFound(String),

    #[error("Failed to serialize frontmatter: {0}")]
    SerializationError(String),

    #[error("Invalid frontmatter format: {0}")]
    InvalidFormat(String),

    #[error("Load error: {0}")]
    LoadError(#[from] LoadError),
}

/// Metadata updates for a spec
#[derive(Debug, Clone, Default)]
pub struct MetadataUpdate {
    pub status: Option<SpecStatus>,
    pub priority: Option<SpecPriority>,
    pub tags: Option<Vec<String>>,
    pub assignee: Option<String>,
    pub depends_on: Option<Vec<String>>,
    pub parent: Option<Option<String>>,
}

impl MetadataUpdate {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_status(mut self, status: SpecStatus) -> Self {
        self.status = Some(status);
        self
    }

    pub fn with_priority(mut self, priority: SpecPriority) -> Self {
        self.priority = Some(priority);
        self
    }

    pub fn with_tags(mut self, tags: Vec<String>) -> Self {
        self.tags = Some(tags);
        self
    }

    pub fn with_assignee(mut self, assignee: String) -> Self {
        self.assignee = Some(assignee);
        self
    }

    pub fn with_depends_on(mut self, depends_on: Vec<String>) -> Self {
        self.depends_on = Some(depends_on);
        self
    }

    pub fn with_parent(mut self, parent: Option<String>) -> Self {
        self.parent = Some(parent);
        self
    }
}

/// Spec writer for updating spec metadata
pub struct SpecWriter {
    specs_dir: PathBuf,
}

impl SpecWriter {
    /// Create a new spec writer for the given directory
    pub fn new<P: AsRef<Path>>(specs_dir: P) -> Self {
        Self {
            specs_dir: specs_dir.as_ref().to_path_buf(),
        }
    }

    /// Update metadata for a spec
    pub fn update_metadata(
        &self,
        spec_path: &str,
        updates: MetadataUpdate,
    ) -> Result<SpecFrontmatter, WriteError> {
        // Load the spec
        let loader = SpecLoader::new(&self.specs_dir);
        let spec = loader
            .load(spec_path)?
            .ok_or_else(|| WriteError::NotFound(spec_path.to_string()))?;

        // Update frontmatter
        let mut frontmatter = spec.frontmatter.clone();
        let previous_status = frontmatter.status;
        let now = Utc::now();

        if let Some(status) = updates.status {
            frontmatter.status = status;
        }

        // Track status transitions so the velocity history persists across
        // adapter-mediated updates the same way it did on the legacy CLI path.
        // Both the transition log and `completed_at` are gated on an actual
        // status change — an unrelated metadata edit (tags, assignee) on an
        // already-Complete spec must not silently back-fill the timestamp.
        if frontmatter.status != previous_status {
            frontmatter.transitions.push(StatusTransition {
                status: frontmatter.status,
                at: now,
            });
            if frontmatter.status == SpecStatus::Complete && frontmatter.completed_at.is_none() {
                frontmatter.completed_at = Some(now);
            }
        }

        if let Some(priority) = updates.priority {
            frontmatter.priority = Some(priority);
        }

        if let Some(tags) = updates.tags {
            frontmatter.tags = tags;
        }

        if let Some(assignee) = updates.assignee {
            if assignee.is_empty() {
                frontmatter.assignee = None;
            } else {
                frontmatter.assignee = Some(assignee);
            }
        }

        if let Some(depends_on) = updates.depends_on {
            frontmatter.depends_on = depends_on;
        }

        if let Some(parent) = updates.parent {
            frontmatter.parent = parent.filter(|value| !value.trim().is_empty());
        }

        // Nothing changed (e.g. re-adding an existing relationship): leave
        // the file, and its updated_at, untouched.
        if frontmatter.same_content_as(&spec.frontmatter) {
            return Ok(spec.frontmatter);
        }

        // Update timestamp
        frontmatter.updated_at = Some(now);

        // Rebuild the spec content with updated frontmatter
        let new_content =
            self.rebuild_spec_with_frontmatter(&spec.content, &spec.frontmatter, &frontmatter)?;

        // Atomic write to file
        self.atomic_write_file(&spec.file_path, &new_content)?;

        Ok(frontmatter)
    }

    /// Rebuild spec content with new frontmatter
    fn rebuild_spec_with_frontmatter(
        &self,
        original_content: &str,
        previous: &SpecFrontmatter,
        frontmatter: &SpecFrontmatter,
    ) -> Result<String, WriteError> {
        // The original_content is just the body (without frontmatter)
        // We don't need to parse it, just append it to the new frontmatter

        // Serialize frontmatter to YAML
        let yaml_str = serde_yaml::to_string(frontmatter)
            .map_err(|e| WriteError::SerializationError(e.to_string()))?;

        // Rebuild with exactly one blank line between frontmatter and body,
        // the layout `create` writes (CRLF files included).
        let body = sync_status_line(
            original_content.trim_start_matches(['\r', '\n']),
            previous,
            frontmatter,
        );
        Ok(format!("---\n{}---\n\n{}", yaml_str, body))
    }

    /// Atomically write content to a file
    fn atomic_write_file(&self, path: &Path, content: &str) -> Result<(), WriteError> {
        // Write to temporary file first
        let temp_path = path.with_extension("tmp");
        fs::write(&temp_path, content)?;

        // Atomic rename
        fs::rename(&temp_path, path)?;

        Ok(())
    }
}

/// Bring the `> **Status**: … · **Priority**: …` line that spec templates
/// put under the title in line with the frontmatter. Only the first such
/// line above the first `## ` section (outside code fences) is touched, a
/// value is rewritten only when that field changed, and it keeps the style
/// it was written in: raw (`planned`), label (`Planned`) or emoji and label.
fn sync_status_line(body: &str, before: &SpecFrontmatter, after: &SpecFrontmatter) -> String {
    const STATUS: &str = "**Status**:";
    const PRIORITY: &str = "**Priority**:";

    let status_changed = before.status != after.status;
    let priority = after.priority.filter(|p| before.priority != Some(*p));
    if !status_changed && priority.is_none() {
        return body.to_string();
    }

    // Priorities have no emoji; an emoji-styled priority gets the label.
    fn restyle(old: &str, raw: &str, label: &str, emoji: Option<&str>) -> String {
        match old.chars().next() {
            Some(c) if !c.is_ascii() => match emoji {
                Some(e) => format!("{e} {label}"),
                None => label.to_string(),
            },
            Some(c) if c.is_ascii_uppercase() => label.to_string(),
            _ => raw.to_string(),
        }
    }

    let mut out = String::with_capacity(body.len());
    let mut in_fence = false;
    let mut done = false;
    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
        } else if !in_fence && line.starts_with("## ") {
            done = true;
        }
        let rest = match line.strip_prefix("> ") {
            Some(r) if !done && !in_fence && r.starts_with(STATUS) => r,
            _ => {
                out.push_str(line);
                continue;
            }
        };
        done = true;
        let (text, eol) = match rest
            .strip_suffix("\r\n")
            .or_else(|| rest.strip_suffix('\n'))
        {
            Some(t) => (t, &rest[t.len()..]),
            None => (rest, ""),
        };
        let segments: Vec<String> = text
            .split(" · ")
            .map(
                |seg| match (seg.strip_prefix(STATUS), seg.strip_prefix(PRIORITY)) {
                    (Some(old), _) if status_changed => {
                        let value = restyle(
                            old.trim(),
                            &after.status.to_string(),
                            after.status_label(),
                            Some(after.status_emoji()),
                        );
                        format!("{STATUS} {value}")
                    }
                    (_, Some(old)) if priority.is_some() => {
                        let raw = priority.map(|p| p.to_string()).unwrap_or_default();
                        let label = format!("{}{}", raw[..1].to_uppercase(), &raw[1..]);
                        format!("{PRIORITY} {}", restyle(old.trim(), &raw, &label, None))
                    }
                    _ => seg.to_string(),
                },
            )
            .collect();
        out.push_str("> ");
        out.push_str(&segments.join(" · "));
        out.push_str(eol);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn create_test_spec(dir: &Path, name: &str) -> PathBuf {
        let spec_dir = dir.join(name);
        fs::create_dir_all(&spec_dir).unwrap();

        let readme_path = spec_dir.join("README.md");
        let content = r#"---
status: planned
created: 2025-01-01
priority: medium
tags:
- test
- example
assignee: tester
---

# Test Spec

This is a test spec for unit testing.

## Overview

Test content here.
"#;
        fs::write(&readme_path, content).unwrap();
        readme_path
    }

    #[test]
    fn test_update_metadata_status() {
        let temp_dir = TempDir::new().unwrap();
        let specs_dir = temp_dir.path();
        create_test_spec(specs_dir, "001-test-spec");

        let writer = SpecWriter::new(specs_dir);
        let updates = MetadataUpdate::new().with_status(SpecStatus::InProgress);

        let result = writer.update_metadata("001-test-spec", updates);
        assert!(result.is_ok());

        let frontmatter = result.unwrap();
        assert_eq!(frontmatter.status, SpecStatus::InProgress);
        assert!(frontmatter.updated_at.is_some());
    }

    #[test]
    fn test_update_metadata_multiple_fields() {
        let temp_dir = TempDir::new().unwrap();
        let specs_dir = temp_dir.path();
        create_test_spec(specs_dir, "002-test-spec");

        let writer = SpecWriter::new(specs_dir);
        let updates = MetadataUpdate::new()
            .with_status(SpecStatus::Complete)
            .with_priority(SpecPriority::High)
            .with_tags(vec!["updated".to_string(), "test".to_string()])
            .with_assignee("new-assignee".to_string());

        let result = writer.update_metadata("002-test-spec", updates);
        assert!(result.is_ok());

        let frontmatter = result.unwrap();
        assert_eq!(frontmatter.status, SpecStatus::Complete);
        assert_eq!(frontmatter.priority, Some(SpecPriority::High));
        assert_eq!(frontmatter.tags, vec!["updated", "test"]);
        assert_eq!(frontmatter.assignee, Some("new-assignee".to_string()));
    }

    #[test]
    fn update_without_changes_leaves_file_untouched() {
        let temp_dir = TempDir::new().unwrap();
        let specs_dir = temp_dir.path();
        let spec_path = create_test_spec(specs_dir, "001-example-feature");
        let original = fs::read_to_string(&spec_path).unwrap();
        let writer = SpecWriter::new(specs_dir);

        // Same values as already on disk: no write, no updated_at.
        let fm = writer
            .update_metadata(
                "001-example-feature",
                MetadataUpdate::new()
                    .with_status(SpecStatus::Planned)
                    .with_priority(SpecPriority::Medium)
                    .with_tags(vec!["test".into(), "example".into()]),
            )
            .unwrap();
        assert!(fm.updated_at.is_none());
        assert_eq!(fs::read_to_string(&spec_path).unwrap(), original);

        // Adding a dependency is a change...
        let fm = writer
            .update_metadata(
                "001-example-feature",
                MetadataUpdate::new().with_depends_on(vec!["018-foo".into()]),
            )
            .unwrap();
        let first_updated_at = fm.updated_at.expect("a real change sets updated_at");
        let after_add = fs::read_to_string(&spec_path).unwrap();
        assert!(after_add.contains("018-foo"), "{after_add}");

        // ...re-adding the same dependency is not.
        let fm = writer
            .update_metadata(
                "001-example-feature",
                MetadataUpdate::new().with_depends_on(vec!["018-foo".into()]),
            )
            .unwrap();
        assert_eq!(fm.updated_at, Some(first_updated_at));
        assert_eq!(fs::read_to_string(&spec_path).unwrap(), after_add);
    }

    #[test]
    fn real_status_change_still_records_transition_after_noop() {
        let temp_dir = TempDir::new().unwrap();
        let specs_dir = temp_dir.path();
        create_test_spec(specs_dir, "001-example-feature");
        let writer = SpecWriter::new(specs_dir);

        // Same status: nothing recorded.
        let fm = writer
            .update_metadata(
                "001-example-feature",
                MetadataUpdate::new().with_status(SpecStatus::Planned),
            )
            .unwrap();
        assert!(fm.transitions.is_empty());
        assert!(fm.completed_at.is_none());

        // Real change to complete: transition, completed_at and updated_at.
        let fm = writer
            .update_metadata(
                "001-example-feature",
                MetadataUpdate::new().with_status(SpecStatus::Complete),
            )
            .unwrap();
        assert_eq!(fm.transitions.len(), 1);
        assert_eq!(fm.transitions[0].status, SpecStatus::Complete);
        assert!(fm.completed_at.is_some());
        assert!(fm.updated_at.is_some());

        // Re-sending complete is a no-op: no second transition.
        let again = writer
            .update_metadata(
                "001-example-feature",
                MetadataUpdate::new().with_status(SpecStatus::Complete),
            )
            .unwrap();
        assert_eq!(again.transitions.len(), 1);
        assert_eq!(again.updated_at, fm.updated_at);
    }

    #[test]
    fn update_keeps_blank_line_between_frontmatter_and_title() {
        let temp_dir = TempDir::new().unwrap();
        let specs_dir = temp_dir.path();
        let readme = create_test_spec(specs_dir, "001-example-feature");
        let before = fs::read_to_string(&readme).unwrap();
        assert!(before.contains("---\n\n# "), "fixture: {before}");

        SpecWriter::new(specs_dir)
            .update_metadata(
                "001-example-feature",
                MetadataUpdate::new().with_status(SpecStatus::InProgress),
            )
            .unwrap();

        let after = fs::read_to_string(&readme).unwrap();
        assert!(after.contains("---\n\n# "), "{after}");
        // The body is otherwise unchanged.
        let body = |s: &str| s.split_once("\n---\n").unwrap().1.trim_start().to_string();
        assert_eq!(body(&after), body(&before));
    }

    fn write_with_status_line(dir: &Path, name: &str, line: &str) -> PathBuf {
        let spec_dir = dir.join(name);
        fs::create_dir_all(&spec_dir).unwrap();
        let readme = spec_dir.join("README.md");
        fs::write(
            &readme,
            format!(
                "---\nstatus: planned\ncreated: 2025-01-01\npriority: low\n---\n\n# Example\n\n{line}\n\n## Overview\n\n> **Status**: keep me\n"
            ),
        )
        .unwrap();
        readme
    }

    #[test]
    fn status_line_in_body_follows_status_and_priority() {
        let temp_dir = TempDir::new().unwrap();
        let readme = write_with_status_line(
            temp_dir.path(),
            "001-example-feature",
            "> **Status**: planned · **Priority**: low · **Created**: 2025-01-01",
        );
        SpecWriter::new(temp_dir.path())
            .update_metadata(
                "001-example-feature",
                MetadataUpdate::new()
                    .with_status(SpecStatus::InProgress)
                    .with_priority(SpecPriority::High),
            )
            .unwrap();
        let text = fs::read_to_string(&readme).unwrap();
        assert!(
            text.contains(
                "> **Status**: in-progress · **Priority**: high · **Created**: 2025-01-01\n"
            ),
            "{text}"
        );
        // Only the first status line, above the first section, is touched.
        assert!(text.contains("> **Status**: keep me"), "{text}");
    }

    #[test]
    fn status_line_keeps_its_display_style() {
        let temp_dir = TempDir::new().unwrap();
        let readme = write_with_status_line(
            temp_dir.path(),
            "001-example-feature",
            "> **Status**: 🗓️ Planned · **Priority**: Low · **Created**: 2025-01-01",
        );
        SpecWriter::new(temp_dir.path())
            .update_metadata(
                "001-example-feature",
                MetadataUpdate::new()
                    .with_status(SpecStatus::Complete)
                    .with_priority(SpecPriority::High),
            )
            .unwrap();
        let text = fs::read_to_string(&readme).unwrap();
        assert!(
            text.contains(
                "> **Status**: ✅ Complete · **Priority**: High · **Created**: 2025-01-01\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn update_of_crlf_spec_keeps_a_single_blank_line() {
        let temp_dir = TempDir::new().unwrap();
        let spec_dir = temp_dir.path().join("001-example-feature");
        fs::create_dir_all(&spec_dir).unwrap();
        let readme = spec_dir.join("README.md");
        fs::write(
            &readme,
            "---\r\nstatus: planned\r\ncreated: 2025-01-01\r\n---\r\n\r\n# Example\r\n\r\nBody.\r\n",
        )
        .unwrap();

        SpecWriter::new(temp_dir.path())
            .update_metadata(
                "001-example-feature",
                MetadataUpdate::new().with_status(SpecStatus::InProgress),
            )
            .unwrap();

        let after = fs::read_to_string(&readme).unwrap();
        assert!(after.contains("---\n\n# Example"), "{after:?}");
        assert!(!after.contains("---\n\n\r\n"), "{after:?}");
    }

    #[test]
    fn status_line_ignores_fences_and_unchanged_fields() {
        let temp_dir = TempDir::new().unwrap();
        let spec_dir = temp_dir.path().join("001-example-feature");
        fs::create_dir_all(&spec_dir).unwrap();
        let readme = spec_dir.join("README.md");
        fs::write(
            &readme,
            "---\r\nstatus: planned\r\ncreated: 2025-01-01\r\npriority: low\r\n---\r\n\r\n# Example\r\n\r\n```md\r\n## not a section\r\n> **Status**: in a fence\r\n```\r\n\r\n> **Status**: planned (blocked) · **Priority**: low\r\n",
        )
        .unwrap();
        let writer = SpecWriter::new(temp_dir.path());

        // A tag-only change leaves the line exactly as written.
        writer
            .update_metadata(
                "001-example-feature",
                MetadataUpdate::new().with_tags(vec!["x".into()]),
            )
            .unwrap();
        let text = fs::read_to_string(&readme).unwrap();
        assert!(
            text.contains("> **Status**: planned (blocked) · **Priority**: low\r\n"),
            "{text:?}"
        );

        // A priority change rewrites only the priority, keeps CRLF, and
        // leaves the fenced example alone.
        writer
            .update_metadata(
                "001-example-feature",
                MetadataUpdate::new().with_priority(SpecPriority::High),
            )
            .unwrap();
        let text = fs::read_to_string(&readme).unwrap();
        assert!(
            text.contains("> **Status**: planned (blocked) · **Priority**: high\r\n"),
            "{text:?}"
        );
        assert!(text.contains("> **Status**: in a fence\r\n"), "{text:?}");
    }

    #[test]
    fn test_update_preserves_content() {
        let temp_dir = TempDir::new().unwrap();
        let specs_dir = temp_dir.path();
        let spec_path = create_test_spec(specs_dir, "003-test-spec");

        let writer = SpecWriter::new(specs_dir);
        let updates = MetadataUpdate::new().with_status(SpecStatus::InProgress);

        writer.update_metadata("003-test-spec", updates).unwrap();

        let new_content = fs::read_to_string(&spec_path).unwrap();

        // Check that body content is preserved
        assert!(new_content.contains("# Test Spec"));
        assert!(new_content.contains("This is a test spec for unit testing."));
        assert!(new_content.contains("## Overview"));
        assert!(new_content.contains("Test content here."));

        // Check that status was updated
        assert!(new_content.contains("status: in-progress"));
    }

    #[test]
    fn test_atomic_write() {
        let temp_dir = TempDir::new().unwrap();
        let test_file = temp_dir.path().join("test.txt");

        let writer = SpecWriter::new(temp_dir.path());
        let result = writer.atomic_write_file(&test_file, "test content");

        assert!(result.is_ok());
        assert!(test_file.exists());
        assert_eq!(fs::read_to_string(&test_file).unwrap(), "test content");

        // Verify temp file was cleaned up
        let temp_file = test_file.with_extension("tmp");
        assert!(!temp_file.exists());
    }
}
