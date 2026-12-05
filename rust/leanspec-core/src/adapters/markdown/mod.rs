//! Markdown adapter — the reference [`Adapter`] implementation.
//!
//! Wraps the markdown-specific loader, writer, and archiver to speak the
//! [`Adapter`] trait, mapping each spec's YAML frontmatter and body content
//! onto the [`SpecDoc`] shape with a declared [`SpecSchema`].

mod archiver;
mod graph;
mod loader;
mod writer;

pub mod content;
pub mod types;

pub use graph::{CompleteDependencyGraph, DependencyGraph, ImpactRadius};
pub use loader::SpecHierarchyNode;
pub use types::{
    SpecFilterOptions, SpecFrontmatter, SpecInfo, SpecPriority, SpecStatus, StatusTransition,
};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use super::{Adapter, AdapterCapabilities, AdapterError, ListFilter, SearchHit, SearchOptions};
use crate::model::{
    semantic, CreateRequest, EnumOption, FieldDef, FieldDisplay, FieldKind, FieldValue, ItemLink,
    LinkTypeDef, SpecDoc, SpecSchema, UpdateRequest,
};
use crate::search::{search_specs_with_options, SearchOptions as LegacySearchOptions};
use archiver::SpecArchiver;
use loader::{LoadError, SpecLoader};
use writer::{MetadataUpdate, SpecWriter};

/// Metadata field keys declared by the markdown adapter schema.
pub mod field {
    pub const STATUS: &str = "status";
    pub const PRIORITY: &str = "priority";
    pub const TAGS: &str = "tags";
    pub const ASSIGNEE: &str = "assignee";
    pub const REVIEWER: &str = "reviewer";
    pub const ISSUE: &str = "issue";
    pub const PR: &str = "pr";
    pub const EPIC: &str = "epic";
    pub const BREAKING: &str = "breaking";
    pub const DUE: &str = "due";
    pub const CREATED: &str = "created";
    pub const CONTENT: &str = "content";
}

/// Link type keys declared by the markdown adapter schema.
pub mod link {
    pub const PARENT: &str = "parent";
    pub const CHILD: &str = "child";
    pub const DEPENDS_ON: &str = "depends_on";
}

/// Stable schema id for the markdown adapter.
pub const SCHEMA_ID: &str = "leanspec:markdown";

fn status_options() -> Vec<EnumOption> {
    vec![
        EnumOption {
            value: "draft".into(),
            label: "Draft".into(),
            color: Some("#6b7280".into()),
            icon: Some("file-text".into()),
            description: Some("Being written".into()),
        },
        EnumOption {
            value: "planned".into(),
            label: "Planned".into(),
            color: Some("#3b82f6".into()),
            icon: Some("calendar".into()),
            description: Some("Approved, not started".into()),
        },
        EnumOption {
            value: "in-progress".into(),
            label: "In Progress".into(),
            color: Some("#f59e0b".into()),
            icon: Some("loader".into()),
            description: Some("Actively being built".into()),
        },
        EnumOption {
            value: "complete".into(),
            label: "Complete".into(),
            color: Some("#10b981".into()),
            icon: Some("check-circle".into()),
            description: Some("Done and verified".into()),
        },
        EnumOption {
            value: "archived".into(),
            label: "Archived".into(),
            color: Some("#9ca3af".into()),
            icon: Some("archive".into()),
            description: Some("No longer active".into()),
        },
    ]
}

fn priority_options() -> Vec<EnumOption> {
    vec![
        EnumOption {
            value: "low".into(),
            label: "Low".into(),
            color: Some("#6b7280".into()),
            icon: None,
            description: None,
        },
        EnumOption {
            value: "medium".into(),
            label: "Medium".into(),
            color: Some("#3b82f6".into()),
            icon: None,
            description: None,
        },
        EnumOption {
            value: "high".into(),
            label: "High".into(),
            color: Some("#f59e0b".into()),
            icon: None,
            description: None,
        },
        EnumOption {
            value: "critical".into(),
            label: "Critical".into(),
            color: Some("#ef4444".into()),
            icon: None,
            description: None,
        },
    ]
}

fn build_schema() -> SpecSchema {
    SpecSchema {
        id: SCHEMA_ID.into(),
        name: "Markdown".into(),
        extends: None,
        fields: vec![
            FieldDef {
                key: field::STATUS.into(),
                label: "Status".into(),
                kind: FieldKind::Enum {
                    options: status_options(),
                    multi: false,
                    allow_custom: false,
                    dynamic: false,
                },
                display: FieldDisplay::Inline,
                required: true,
                semantic: Some(semantic::STATUS.to_string()),
                ai_hint: Some("Current workflow state of this spec".into()),
                placeholder: None,
            },
            FieldDef {
                key: field::PRIORITY.into(),
                label: "Priority".into(),
                kind: FieldKind::Enum {
                    options: priority_options(),
                    multi: false,
                    allow_custom: false,
                    dynamic: false,
                },
                display: FieldDisplay::Inline,
                required: false,
                semantic: Some(semantic::PRIORITY.to_string()),
                ai_hint: None,
                placeholder: None,
            },
            FieldDef {
                key: field::TAGS.into(),
                label: "Tags".into(),
                kind: FieldKind::Enum {
                    options: vec![],
                    multi: true,
                    allow_custom: true,
                    dynamic: false,
                },
                display: FieldDisplay::Inline,
                required: false,
                semantic: Some(semantic::TAGS.to_string()),
                ai_hint: None,
                placeholder: None,
            },
            FieldDef {
                key: field::ASSIGNEE.into(),
                label: "Assignee".into(),
                kind: FieldKind::Enum {
                    options: vec![],
                    multi: false,
                    allow_custom: true,
                    dynamic: true,
                },
                display: FieldDisplay::Inline,
                required: false,
                semantic: Some(semantic::ASSIGNEE.to_string()),
                ai_hint: None,
                placeholder: Some("@username".into()),
            },
            FieldDef {
                key: field::REVIEWER.into(),
                label: "Reviewer".into(),
                kind: FieldKind::Enum {
                    options: vec![],
                    multi: false,
                    allow_custom: true,
                    dynamic: true,
                },
                display: FieldDisplay::Inline,
                required: false,
                semantic: Some(semantic::REVIEWER.to_string()),
                ai_hint: None,
                placeholder: Some("@username".into()),
            },
            FieldDef {
                key: field::ISSUE.into(),
                label: "Linked Issue".into(),
                kind: FieldKind::Text,
                display: FieldDisplay::Inline,
                required: false,
                semantic: None,
                ai_hint: None,
                placeholder: Some("#123".into()),
            },
            FieldDef {
                key: field::PR.into(),
                label: "Linked PR".into(),
                kind: FieldKind::Text,
                display: FieldDisplay::Inline,
                required: false,
                semantic: None,
                ai_hint: None,
                placeholder: Some("#456".into()),
            },
            FieldDef {
                key: field::EPIC.into(),
                label: "Epic".into(),
                kind: FieldKind::Text,
                display: FieldDisplay::Inline,
                required: false,
                semantic: None,
                ai_hint: None,
                placeholder: None,
            },
            FieldDef {
                key: field::BREAKING.into(),
                label: "Breaking Change".into(),
                kind: FieldKind::Bool,
                display: FieldDisplay::Inline,
                required: false,
                semantic: None,
                ai_hint: None,
                placeholder: None,
            },
            FieldDef {
                key: field::DUE.into(),
                label: "Due Date".into(),
                kind: FieldKind::Text,
                display: FieldDisplay::Inline,
                required: false,
                semantic: Some(semantic::DUE_DATE.to_string()),
                ai_hint: None,
                placeholder: Some("YYYY-MM-DD".into()),
            },
            FieldDef {
                key: field::CREATED.into(),
                label: "Created".into(),
                kind: FieldKind::Text,
                display: FieldDisplay::Inline,
                required: true,
                semantic: None,
                ai_hint: None,
                placeholder: None,
            },
            FieldDef {
                key: field::CONTENT.into(),
                label: "Content".into(),
                kind: FieldKind::LongText,
                display: FieldDisplay::Section,
                required: false,
                semantic: None,
                ai_hint: Some("Full spec body in markdown format".into()),
                placeholder: None,
            },
        ],
        link_types: vec![
            LinkTypeDef {
                key: link::PARENT.into(),
                label: "Parent".into(),
                inverse_key: Some(link::CHILD.into()),
                inverse_label: Some("Child".into()),
            },
            LinkTypeDef {
                key: link::CHILD.into(),
                label: "Child".into(),
                inverse_key: Some(link::PARENT.into()),
                inverse_label: Some("Parent".into()),
            },
            LinkTypeDef {
                key: link::DEPENDS_ON.into(),
                label: "Depends on".into(),
                inverse_key: Some("blocked_by".into()),
                inverse_label: Some("Blocked by".into()),
            },
        ],
    }
}

fn build_capabilities() -> AdapterCapabilities {
    AdapterCapabilities {
        name: "markdown".into(),
        supports_create: true,
        supports_update: true,
        supports_delete: true,
        supports_search: true,
        supports_webhooks: false,
        default_schema: SCHEMA_ID.into(),
    }
}

/// [`Adapter`] over a local `specs/` directory of markdown files.
pub struct MarkdownAdapter {
    specs_dir: PathBuf,
    capabilities: AdapterCapabilities,
    schema: SpecSchema,
}

impl MarkdownAdapter {
    pub fn new<P: AsRef<Path>>(specs_dir: P) -> Self {
        Self {
            specs_dir: specs_dir.as_ref().to_path_buf(),
            capabilities: build_capabilities(),
            schema: build_schema(),
        }
    }

    pub fn specs_dir(&self) -> &Path {
        &self.specs_dir
    }

    /// Directory of the spec `id` resolves to, using the same lookup as
    /// [`Adapter::get`]: a directory name, a bare number (exact match only),
    /// or a partial name.
    pub fn spec_dir(&self, id: &str) -> Result<PathBuf, AdapterError> {
        let info = SpecLoader::new(&self.specs_dir)
            .load(id)
            .map_err(|e| load_error(id, e))?
            .ok_or_else(|| AdapterError::NotFound(id.to_string()))?;
        info.file_path
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| AdapterError::NotFound(id.to_string()))
    }

    /// Rewrite link targets given as a bare spec number ("018", "18") to the
    /// full id of the spec with exactly that number, so stored links are
    /// canonical. Unknown numbers are kept as written; an ambiguous number is
    /// an error.
    fn resolve_link_numbers(&self, links: &[ItemLink]) -> Result<Vec<ItemLink>, AdapterError> {
        links
            .iter()
            .map(|l| {
                let mut l = l.clone();
                let is_number =
                    !l.target_id.is_empty() && l.target_id.bytes().all(|b| b.is_ascii_digit());
                if is_number {
                    match self.get(&l.target_id) {
                        Ok(doc) => l.target_id = doc.id,
                        Err(AdapterError::NotFound(_)) => {}
                        Err(e) => return Err(e),
                    }
                }
                Ok(l)
            })
            .collect()
    }

    /// Invalidate cached spec entries for a changed path on disk.
    ///
    /// Used by file-system watchers to keep the in-memory cache coherent when
    /// spec files change outside of the adapter's own write operations.
    pub fn invalidate_path(&self, path: &Path) {
        SpecLoader::invalidate_cached_path(path);
    }

    fn next_spec_number(&self) -> Result<u32, AdapterError> {
        let loader = SpecLoader::new(&self.specs_dir);
        let specs = loader
            .load_all_metadata()
            .map_err(|e| AdapterError::ParseError {
                path: self.specs_dir.display().to_string(),
                reason: e.to_string(),
            })?;
        let max = specs.iter().filter_map(|s| s.number()).max().unwrap_or(0);
        Ok(max + 1)
    }
}

/// Project a [`SpecInfo`] (markdown-internal type) into a [`SpecDoc`].
pub fn spec_info_to_doc(info: &SpecInfo) -> SpecDoc {
    let fm = &info.frontmatter;
    let mut fields: HashMap<String, FieldValue> = HashMap::new();

    fields.insert(
        field::STATUS.into(),
        FieldValue::String(fm.status.to_string()),
    );
    if let Some(p) = fm.priority {
        fields.insert(field::PRIORITY.into(), FieldValue::String(p.to_string()));
    }
    if !fm.tags.is_empty() {
        fields.insert(field::TAGS.into(), FieldValue::Strings(fm.tags.clone()));
    }
    if let Some(ref a) = fm.assignee {
        fields.insert(field::ASSIGNEE.into(), FieldValue::String(a.clone()));
    }
    if let Some(ref r) = fm.reviewer {
        fields.insert(field::REVIEWER.into(), FieldValue::String(r.clone()));
    }
    if let Some(ref i) = fm.issue {
        fields.insert(field::ISSUE.into(), FieldValue::String(i.clone()));
    }
    if let Some(ref p) = fm.pr {
        fields.insert(field::PR.into(), FieldValue::String(p.clone()));
    }
    if let Some(ref e) = fm.epic {
        fields.insert(field::EPIC.into(), FieldValue::String(e.clone()));
    }
    if let Some(b) = fm.breaking {
        fields.insert(field::BREAKING.into(), FieldValue::Bool(b));
    }
    if let Some(ref d) = fm.due {
        fields.insert(field::DUE.into(), FieldValue::String(d.clone()));
    }
    fields.insert(
        field::CREATED.into(),
        FieldValue::String(fm.created.clone()),
    );
    if !info.content.is_empty() {
        fields.insert(
            field::CONTENT.into(),
            FieldValue::String(info.content.clone()),
        );
    }

    let mut links: Vec<ItemLink> = Vec::new();
    if let Some(ref parent) = fm.parent {
        links.push(ItemLink {
            link_type: link::PARENT.into(),
            target_id: parent.clone(),
            target_title: None,
        });
    }
    for dep in &fm.depends_on {
        links.push(ItemLink {
            link_type: link::DEPENDS_ON.into(),
            target_id: dep.clone(),
            target_title: None,
        });
    }

    // `id` is the leaf directory name (e.g. `002-child`), which is ambiguous
    // for sub-specs. Stash the resolved README path in `raw` so callers like
    // `view --raw` can read the underlying file without re-implementing the
    // discovery walk.
    let raw = serde_json::json!({
        "file_path": info.file_path.to_string_lossy(),
    });

    SpecDoc {
        id: info.path.clone(),
        title: info.title.clone(),
        schema_id: SCHEMA_ID.into(),
        fields,
        links,
        created_at: fm.created_at,
        updated_at: fm.updated_at,
        url: None,
        raw: Some(raw),
    }
}

/// Build a markdown [`SpecInfo`] from a [`SpecDoc`] for code that still needs
/// the typed markdown view (e.g. running the file-oriented validators).
///
/// `body_override` lets callers supply the on-disk body when the doc was loaded
/// without it; if `None` the body comes from the doc's content field.
pub fn doc_to_spec_info(
    doc: &SpecDoc,
    file_path: PathBuf,
    body_override: Option<String>,
) -> SpecInfo {
    use crate::adapters::markdown::types::SpecFrontmatter;
    use std::str::FromStr;

    let status = doc
        .fields
        .get(field::STATUS)
        .and_then(|v| v.as_str())
        .and_then(|s| SpecStatus::from_str(s).ok())
        .unwrap_or(SpecStatus::Draft);

    let priority = doc
        .fields
        .get(field::PRIORITY)
        .and_then(|v| v.as_str())
        .and_then(|s| SpecPriority::from_str(s).ok());

    let tags = doc
        .fields
        .get(field::TAGS)
        .and_then(|v| v.as_strings())
        .map(|s| s.to_vec())
        .unwrap_or_default();

    let assignee = doc
        .fields
        .get(field::ASSIGNEE)
        .and_then(|v| v.as_str())
        .map(String::from);
    let reviewer = doc
        .fields
        .get(field::REVIEWER)
        .and_then(|v| v.as_str())
        .map(String::from);
    let issue = doc
        .fields
        .get(field::ISSUE)
        .and_then(|v| v.as_str())
        .map(String::from);
    let pr = doc
        .fields
        .get(field::PR)
        .and_then(|v| v.as_str())
        .map(String::from);
    let epic = doc
        .fields
        .get(field::EPIC)
        .and_then(|v| v.as_str())
        .map(String::from);
    let breaking = doc.fields.get(field::BREAKING).and_then(|v| v.as_bool());
    let due = doc
        .fields
        .get(field::DUE)
        .and_then(|v| v.as_str())
        .map(String::from);
    let created = doc
        .fields
        .get(field::CREATED)
        .and_then(|v| v.as_str())
        .map(String::from)
        .unwrap_or_default();

    let parent = doc
        .links
        .iter()
        .find(|l| l.link_type == link::PARENT)
        .map(|l| l.target_id.clone());
    let depends_on: Vec<String> = doc
        .links
        .iter()
        .filter(|l| l.link_type == link::DEPENDS_ON)
        .map(|l| l.target_id.clone())
        .collect();

    let content = body_override.unwrap_or_else(|| {
        doc.fields
            .get(field::CONTENT)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    });

    SpecInfo {
        path: doc.id.clone(),
        title: doc.title.clone(),
        frontmatter: SpecFrontmatter {
            status,
            created,
            priority,
            tags,
            depends_on,
            parent,
            assignee,
            reviewer,
            issue,
            pr,
            epic,
            breaking,
            due,
            updated: None,
            completed: None,
            created_at: doc.created_at,
            updated_at: doc.updated_at,
            completed_at: None,
            transitions: Vec::new(),
            custom: std::collections::HashMap::new(),
        },
        content,
        file_path,
        is_sub_spec: false,
        parent_spec: None,
    }
}

/// `true` when a link target refers to the spec `spec_id`: either the full id,
/// or a bare number (as written by `--depends-on 006`) equal to the spec's
/// numeric prefix.
#[must_use]
pub fn link_target_matches(target: &str, spec_id: &str) -> bool {
    if target == spec_id {
        return true;
    }
    fn number(s: &str) -> Option<u32> {
        let digits = s.split('-').next()?;
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        digits.parse().ok()
    }
    target.bytes().all(|b| b.is_ascii_digit())
        && number(target).is_some()
        && number(target) == number(spec_id)
}

/// The spec a link target points to, among `docs`: the spec with exactly
/// that id, or else the only spec whose number a bare-number target names.
/// `None` when no spec matches, or when several specs share the number.
#[must_use]
pub fn resolve_link_target<'a>(target: &str, docs: &'a [SpecDoc]) -> Option<&'a SpecDoc> {
    if let Some(doc) = docs.iter().find(|d| d.id == target) {
        return Some(doc);
    }
    let mut matches = docs.iter().filter(|d| link_target_matches(target, &d.id));
    match (matches.next(), matches.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

/// Verify umbrella completion for a [`SpecDoc`] against a list of sibling docs.
///
/// HTTP handlers use this to enforce that all children are complete before
/// allowing an umbrella spec to transition to `complete`. Operates purely on
/// the schema-driven doc shape — no SpecInfo/file-system coupling.
pub fn umbrella_completion_for_docs(
    spec_id: &str,
    all_docs: &[SpecDoc],
) -> crate::types::UmbrellaVerificationResult {
    use crate::types::{IncompleteChildSpec, Progress, UmbrellaVerificationResult};

    let children: Vec<&SpecDoc> = all_docs
        .iter()
        .filter(|d| {
            d.links
                .iter()
                .any(|l| l.link_type == link::PARENT && l.target_id == spec_id)
        })
        .collect();

    if children.is_empty() {
        return UmbrellaVerificationResult::not_umbrella();
    }

    let incomplete: Vec<IncompleteChildSpec> = children
        .iter()
        .filter(|d| {
            let status = d
                .fields
                .get(field::STATUS)
                .and_then(|v| v.as_str())
                .unwrap_or("");
            status != "complete" && status != "archived"
        })
        .map(|d| IncompleteChildSpec {
            path: d.id.clone(),
            title: d.title.clone(),
            status: d
                .fields
                .get(field::STATUS)
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        })
        .collect();

    let completed = children.len() - incomplete.len();
    let total = children.len();
    let percentage = if total > 0 {
        (completed as f64 / total as f64) * 100.0
    } else {
        100.0
    };

    let suggestions = if incomplete.is_empty() {
        Vec::new()
    } else {
        let mut s = vec![format!(
            "Complete {} child spec(s) before marking umbrella as complete",
            incomplete.len()
        )];
        for spec in incomplete.iter().take(3) {
            s.push(format!("  - {} ({})", spec.path, spec.status));
        }
        if incomplete.len() > 3 {
            s.push(format!("  ... and {} more", incomplete.len() - 3));
        }
        s.push("Or use force=true to mark complete anyway".to_string());
        s
    };

    UmbrellaVerificationResult {
        is_complete: incomplete.is_empty(),
        incomplete_children: incomplete,
        progress: Progress {
            completed,
            total,
            percentage,
        },
        suggestions,
    }
}

/// Read a single-select field. Accepts [`FieldValue::String`] (the canonical
/// single-select shape) and, for tolerance, a one-element
/// [`FieldValue::Strings`]. Any other shape is rejected so a value the caller
/// supplied is never silently dropped.
fn single_select<'a>(
    fields: &'a HashMap<String, FieldValue>,
    key: &str,
) -> Result<Option<&'a str>, AdapterError> {
    match fields.get(key) {
        None => Ok(None),
        Some(FieldValue::String(s)) => Ok(Some(s.as_str())),
        Some(FieldValue::Strings(v)) if v.len() == 1 => Ok(Some(v[0].as_str())),
        Some(other) => Err(AdapterError::InvalidField {
            adapter: "markdown".into(),
            reason: format!("field '{key}' expects a single string value, got {other:?}"),
        }),
    }
}

fn fields_to_frontmatter(
    fields: &HashMap<String, FieldValue>,
    links: &[ItemLink],
) -> Result<SpecFrontmatter, AdapterError> {
    let status_str = single_select(fields, field::STATUS)?.unwrap_or("draft");
    let status = SpecStatus::from_str(status_str).map_err(|e| AdapterError::InvalidField {
        adapter: "markdown".into(),
        reason: e,
    })?;

    let created = fields
        .get(field::CREATED)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d").to_string());

    let priority = match single_select(fields, field::PRIORITY)? {
        Some(p) => Some(
            SpecPriority::from_str(p).map_err(|e| AdapterError::InvalidField {
                adapter: "markdown".into(),
                reason: e,
            })?,
        ),
        None => None,
    };

    let tags = fields
        .get(field::TAGS)
        .and_then(|v| v.as_strings())
        .map(|s| s.to_vec())
        .unwrap_or_default();

    let assignee = fields
        .get(field::ASSIGNEE)
        .and_then(|v| v.as_str())
        .map(String::from);
    let reviewer = fields
        .get(field::REVIEWER)
        .and_then(|v| v.as_str())
        .map(String::from);
    let issue = fields
        .get(field::ISSUE)
        .and_then(|v| v.as_str())
        .map(String::from);
    let pr = fields
        .get(field::PR)
        .and_then(|v| v.as_str())
        .map(String::from);
    let epic = fields
        .get(field::EPIC)
        .and_then(|v| v.as_str())
        .map(String::from);
    let breaking = fields.get(field::BREAKING).and_then(|v| v.as_bool());
    let due = fields
        .get(field::DUE)
        .and_then(|v| v.as_str())
        .map(String::from);

    let parent = links
        .iter()
        .find(|l| l.link_type == link::PARENT)
        .map(|l| l.target_id.clone());
    let depends_on: Vec<String> = links
        .iter()
        .filter(|l| l.link_type == link::DEPENDS_ON)
        .map(|l| l.target_id.clone())
        .collect();

    // Typed-string fields on `SpecFrontmatter` that round-trip through the
    // adapter as `FieldValue::String`. Surfacing them in fields without
    // pulling them into the typed struct would produce duplicate YAML keys
    // when serde flattens `custom`.
    let updated = fields
        .get("updated")
        .and_then(|v| v.as_str())
        .map(String::from);
    let completed = fields
        .get("completed")
        .and_then(|v| v.as_str())
        .map(String::from);
    let created_at = fields
        .get("created_at")
        .and_then(|v| v.as_str())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.with_timezone(&chrono::Utc));
    let updated_at = fields
        .get("updated_at")
        .and_then(|v| v.as_str())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.with_timezone(&chrono::Utc));
    let completed_at = fields
        .get("completed_at")
        .and_then(|v| v.as_str())
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|t| t.with_timezone(&chrono::Utc));

    // Any field key not handled above is preserved as custom frontmatter —
    // keeps adapter-specific keys (e.g. `severity`, project-defined enums) on
    // disk rather than silently dropping them. Typed keys must be excluded
    // here because `SpecFrontmatter` flattens `custom`, which would otherwise
    // emit duplicate YAML keys.
    let known_keys = [
        field::STATUS,
        field::PRIORITY,
        field::TAGS,
        field::ASSIGNEE,
        field::REVIEWER,
        field::ISSUE,
        field::PR,
        field::EPIC,
        field::BREAKING,
        field::DUE,
        field::CREATED,
        field::CONTENT,
        "created_at",
        "updated_at",
        "completed_at",
        "updated",
        "completed",
        "transitions",
        "parent",
        "depends_on",
    ];
    let mut custom = std::collections::HashMap::new();
    for (key, value) in fields {
        if known_keys.contains(&key.as_str()) {
            continue;
        }
        let yaml_value = match value {
            FieldValue::String(s) => serde_yaml::Value::String(s.clone()),
            FieldValue::Bool(b) => serde_yaml::Value::Bool(*b),
            FieldValue::Number(n) => serde_yaml::Value::Number(serde_yaml::Number::from(*n)),
            FieldValue::Strings(v) => serde_yaml::Value::Sequence(
                v.iter()
                    .map(|s| serde_yaml::Value::String(s.clone()))
                    .collect(),
            ),
            _ => continue,
        };
        custom.insert(key.clone(), yaml_value);
    }

    Ok(SpecFrontmatter {
        status,
        created,
        priority,
        tags,
        depends_on,
        parent,
        assignee,
        reviewer,
        issue,
        pr,
        epic,
        breaking,
        due,
        updated,
        completed,
        created_at,
        updated_at,
        completed_at,
        transitions: Vec::new(),
        custom,
    })
}

fn fields_to_metadata_update(
    fields: &HashMap<String, FieldValue>,
) -> Result<MetadataUpdate, AdapterError> {
    let mut update = MetadataUpdate::new();

    if let Some(v) = single_select(fields, field::STATUS)? {
        let status = SpecStatus::from_str(v).map_err(|e| AdapterError::InvalidField {
            adapter: "markdown".into(),
            reason: e,
        })?;
        update = update.with_status(status);
    }
    if let Some(v) = single_select(fields, field::PRIORITY)? {
        let priority = SpecPriority::from_str(v).map_err(|e| AdapterError::InvalidField {
            adapter: "markdown".into(),
            reason: e,
        })?;
        update = update.with_priority(priority);
    }
    if let Some(FieldValue::Strings(tags)) = fields.get(field::TAGS) {
        update = update.with_tags(tags.clone());
    }
    if let Some(FieldValue::String(a)) = fields.get(field::ASSIGNEE) {
        update = update.with_assignee(a.clone());
    }

    Ok(update)
}

fn reject_unknown_fields(
    fields: &HashMap<String, FieldValue>,
    schema: &SpecSchema,
) -> Result<(), AdapterError> {
    for key in fields.keys() {
        if schema.field(key).is_none() {
            return Err(AdapterError::InvalidField {
                adapter: "markdown".into(),
                reason: format!(
                    "unknown field '{}' — check the schema for supported fields",
                    key
                ),
            });
        }
    }
    Ok(())
}

impl Adapter for MarkdownAdapter {
    fn capabilities(&self) -> &AdapterCapabilities {
        &self.capabilities
    }

    fn schema(&self) -> &SpecSchema {
        &self.schema
    }

    fn list(&self, filter: &ListFilter) -> Result<Vec<SpecDoc>, AdapterError> {
        let loader = SpecLoader::new(&self.specs_dir);
        let specs = loader.load_all().map_err(|e| AdapterError::ParseError {
            path: self.specs_dir.display().to_string(),
            reason: e.to_string(),
        })?;
        let docs = specs.iter().map(spec_info_to_doc).collect::<Vec<_>>();
        Ok(apply_list_filter(docs, filter))
    }

    fn get(&self, id: &str) -> Result<SpecDoc, AdapterError> {
        let loader = SpecLoader::new(&self.specs_dir);
        let info = loader
            .load(id)
            .map_err(|e| load_error(id, e))?
            .ok_or_else(|| AdapterError::NotFound(id.to_string()))?;
        Ok(spec_info_to_doc(&info))
    }

    fn create(&self, req: &CreateRequest) -> Result<SpecDoc, AdapterError> {
        if let Some(ref id) = req.schema_id {
            if id != SCHEMA_ID {
                return Err(AdapterError::ConfigError(format!(
                    "markdown adapter only supports schema '{}', got '{}'",
                    SCHEMA_ID, id,
                )));
            }
        }

        let slug = req.slug.as_deref().unwrap_or(&req.title);
        let slug = slug_sanitize(slug);
        let number = self.next_spec_number()?;
        let dir_name = format!("{:03}-{}", number, slug);

        let now = chrono::Utc::now();
        let links = self.resolve_link_numbers(&req.links)?;
        let mut frontmatter = fields_to_frontmatter(&req.fields, &links)?;
        if frontmatter.created_at.is_none() {
            frontmatter.created_at = Some(now);
        }
        if frontmatter.updated_at.is_none() {
            frontmatter.updated_at = Some(now);
        }
        let fm_yaml =
            serde_yaml::to_string(&frontmatter).map_err(|e| AdapterError::ParseError {
                path: dir_name.clone(),
                reason: e.to_string(),
            })?;

        let body = req
            .fields
            .get(field::CONTENT)
            .and_then(|v| v.as_str())
            .unwrap_or("## Overview\n\n## Design\n\n## Plan\n\n## Test\n");

        // Callers may pre-render a body with its own H1 heading (e.g. when
        // merging user-supplied content). Avoid duplicating it.
        let trimmed = body.trim_start();
        let file_content = if trimmed.starts_with("# ") || trimmed.starts_with("#\n") {
            format!("---\n{}---\n\n{}", fm_yaml, trimmed)
        } else {
            format!("---\n{}---\n\n# {}\n\n{}", fm_yaml, req.title, body)
        };

        let loader = SpecLoader::new(&self.specs_dir);
        let info = loader
            .create_spec(&dir_name, &req.title, &file_content)
            .map_err(|e| AdapterError::IoError(std::io::Error::other(e.to_string())))?;
        Ok(spec_info_to_doc(&info))
    }

    fn update(&self, id: &str, req: &UpdateRequest) -> Result<SpecDoc, AdapterError> {
        reject_unknown_fields(&req.fields, &self.schema)?;

        let writer = SpecWriter::new(&self.specs_dir);
        let mut meta_update = fields_to_metadata_update(&req.fields)?;

        // First pass: status/priority/tags/assignee + link rewrites go through
        // SpecWriter so we pick up status-transition tracking and atomic writes.
        if let Some(ref links) = req.replace_links {
            let links = self.resolve_link_numbers(links)?;
            let depends: Vec<String> = links
                .iter()
                .filter(|l| l.link_type == link::DEPENDS_ON)
                .map(|l| l.target_id.clone())
                .collect();
            meta_update = meta_update.with_depends_on(depends);

            let parent = links
                .iter()
                .find(|l| l.link_type == link::PARENT)
                .map(|l| l.target_id.clone());
            meta_update = meta_update.with_parent(parent);
        }

        writer
            .update_metadata(id, meta_update)
            .map_err(|e| match e {
                writer::WriteError::NotFound(p) => AdapterError::NotFound(p),
                writer::WriteError::LoadError(e @ LoadError::AmbiguousNumber { .. }) => {
                    load_error(id, e)
                }
                other => AdapterError::IoError(std::io::Error::other(other.to_string())),
            })?;

        // Second pass: title, content body, and extended frontmatter fields
        // (reviewer, issue, pr, epic, breaking, due) rewrite the file directly.
        let loader = SpecLoader::new(&self.specs_dir);
        let spec = loader
            .load(id)
            .map_err(|e| load_error(id, e))?
            .ok_or_else(|| AdapterError::NotFound(id.to_string()))?;

        let mut frontmatter = spec.frontmatter.clone();
        let mut mutated = false;

        macro_rules! apply_str_field {
            ($key:expr, $fm_field:expr) => {
                if let Some(v) = req.fields.get($key).and_then(|v| v.as_str()) {
                    $fm_field = optional_string(v);
                    mutated = true;
                }
            };
        }

        apply_str_field!(field::REVIEWER, frontmatter.reviewer);
        apply_str_field!(field::ISSUE, frontmatter.issue);
        apply_str_field!(field::PR, frontmatter.pr);
        apply_str_field!(field::EPIC, frontmatter.epic);
        apply_str_field!(field::DUE, frontmatter.due);

        if let Some(b) = req.fields.get(field::BREAKING).and_then(|v| v.as_bool()) {
            frontmatter.breaking = Some(b);
            mutated = true;
        }

        // Handle explicit field clears.
        for key in &req.clear {
            match key.as_str() {
                field::REVIEWER => {
                    frontmatter.reviewer = None;
                    mutated = true;
                }
                field::ISSUE => {
                    frontmatter.issue = None;
                    mutated = true;
                }
                field::PR => {
                    frontmatter.pr = None;
                    mutated = true;
                }
                field::EPIC => {
                    frontmatter.epic = None;
                    mutated = true;
                }
                field::BREAKING => {
                    frontmatter.breaking = None;
                    mutated = true;
                }
                field::DUE => {
                    frontmatter.due = None;
                    mutated = true;
                }
                _ => {}
            }
        }

        let title_changed = req.title.is_some();
        let content_changed = req.fields.contains_key(field::CONTENT);

        if mutated || title_changed || content_changed {
            let effective_title = req.title.clone().unwrap_or_else(|| spec.title.clone());
            // The stored body starts with the current `# Title`; drop it so the
            // heading written below is the only one.
            let current_body = strip_leading_title(&spec.content, &spec.title);
            let effective_body = match req.fields.get(field::CONTENT).and_then(|v| v.as_str()) {
                Some(b) => strip_leading_title(b, &effective_title),
                None => current_body.clone(),
            };

            // Write only when something really changed, and then record it.
            let unchanged = frontmatter.same_content_as(&spec.frontmatter)
                && effective_title == spec.title
                && effective_body.trim() == current_body.trim();
            if unchanged {
                return self.get(id);
            }
            frontmatter.updated_at = Some(chrono::Utc::now());

            let fm_yaml =
                serde_yaml::to_string(&frontmatter).map_err(|e| AdapterError::ParseError {
                    path: id.to_string(),
                    reason: e.to_string(),
                })?;
            let new_content = format!(
                "---\n{}---\n\n# {}\n\n{}",
                fm_yaml,
                effective_title,
                effective_body.trim_start_matches('\n'),
            );
            loader
                .update_spec(&spec.path, &new_content)
                .map_err(|e| AdapterError::IoError(std::io::Error::other(e.to_string())))?;
        }

        self.get(id)
    }

    fn delete(&self, id: &str) -> Result<(), AdapterError> {
        SpecArchiver::new(&self.specs_dir)
            .archive(id)
            .map_err(|e| match e {
                archiver::ArchiveError::NotFound(p) => AdapterError::NotFound(p),
                archiver::ArchiveError::LoadError(e @ LoadError::AmbiguousNumber { .. }) => {
                    load_error(id, e)
                }
                other => AdapterError::IoError(std::io::Error::other(other.to_string())),
            })
    }

    fn search(&self, query: &str, opts: &SearchOptions) -> Result<Vec<SearchHit>, AdapterError> {
        let loader = SpecLoader::new(&self.specs_dir);
        let specs = loader.load_all().map_err(|e| AdapterError::ParseError {
            path: self.specs_dir.display().to_string(),
            reason: e.to_string(),
        })?;
        let mut legacy_opts = LegacySearchOptions::new();
        if let Some(limit) = opts.limit {
            legacy_opts = legacy_opts.with_limit(limit);
        }
        let hits = search_specs_with_options(&specs, query, legacy_opts);
        Ok(hits
            .into_iter()
            .map(|r| SearchHit {
                id: r.path,
                score: r.score as f32,
                snippet: None,
            })
            .collect())
    }
}

fn apply_list_filter(docs: Vec<SpecDoc>, filter: &ListFilter) -> Vec<SpecDoc> {
    docs.into_iter()
        .filter(|doc| {
            for (key, allowed) in &filter.fields {
                let ok = match doc.fields.get(key) {
                    Some(FieldValue::String(s)) => allowed.iter().any(|a| a == s),
                    Some(FieldValue::Strings(list)) => {
                        list.iter().any(|s| allowed.iter().any(|a| a == s))
                    }
                    _ => false,
                };
                if !ok {
                    return false;
                }
            }
            if let Some(ref text) = filter.text {
                let needle = text.to_lowercase();
                let content = doc
                    .fields
                    .get(field::CONTENT)
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if !doc.title.to_lowercase().contains(&needle)
                    && !doc.id.to_lowercase().contains(&needle)
                    && !content.to_lowercase().contains(&needle)
                {
                    return false;
                }
            }
            if !filter.include_archived {
                if let Some(FieldValue::String(s)) = doc.fields.get(field::STATUS) {
                    if s == "archived" {
                        return false;
                    }
                }
            }
            true
        })
        .collect()
}

fn optional_string(s: &str) -> Option<String> {
    if s.trim().is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

fn strip_leading_title(body: &str, _fallback_title: &str) -> String {
    let trimmed = body.trim_start_matches('\n');
    if let Some(rest) = trimmed.strip_prefix("# ") {
        let remainder = rest.split_once('\n').map(|x| x.1).unwrap_or("");
        remainder.trim_start_matches('\n').to_string()
    } else {
        trimmed.to_string()
    }
}

fn slug_sanitize(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect::<String>()
        .trim_matches('-')
        .to_string()
}

/// Map a loader error for `id` to an [`AdapterError`]. An ambiguous spec
/// number is a problem with the caller's id, not a parse failure.
fn load_error(id: &str, e: LoadError) -> AdapterError {
    match e {
        LoadError::AmbiguousNumber { .. } => AdapterError::InvalidField {
            adapter: "markdown".into(),
            reason: e.to_string(),
        },
        other => AdapterError::ParseError {
            path: id.to_string(),
            reason: other.to_string(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn write_spec(dir: &Path, name: &str, status: &str, priority: Option<&str>) {
        let spec_dir = dir.join(name);
        std::fs::create_dir_all(&spec_dir).unwrap();
        let priority_line = priority
            .map(|p| format!("priority: {}\n", p))
            .unwrap_or_default();
        let content = format!(
            "---\nstatus: {status}\ncreated: '2025-01-01'\n{priority_line}---\n\n# Test {name}\n\nBody.\n"
        );
        std::fs::write(spec_dir.join("README.md"), content).unwrap();
    }

    fn depends_on(targets: &[&str]) -> Vec<ItemLink> {
        targets
            .iter()
            .map(|t| ItemLink {
                link_type: link::DEPENDS_ON.into(),
                target_id: (*t).into(),
                target_title: None,
            })
            .collect()
    }

    fn stored_links(adapter: &MarkdownAdapter, id: &str, kind: &str) -> Vec<String> {
        adapter
            .get(id)
            .unwrap()
            .links
            .into_iter()
            .filter(|l| l.link_type == kind)
            .map(|l| l.target_id)
            .collect()
    }

    #[test]
    fn links_given_as_numbers_are_stored_as_full_ids() {
        let tmp = TempDir::new().unwrap();
        write_spec(tmp.path(), "018-foo", "planned", None);
        write_spec(tmp.path(), "188-bar", "planned", None);
        let adapter = MarkdownAdapter::new(tmp.path());

        let mut links = depends_on(&["018", "188-bar", "999"]);
        links.push(ItemLink {
            link_type: link::PARENT.into(),
            target_id: "18".into(),
            target_title: None,
        });
        let doc = adapter
            .create(&CreateRequest {
                slug: Some("example-feature".into()),
                title: "Example Feature".into(),
                schema_id: None,
                fields: HashMap::new(),
                links,
            })
            .unwrap();
        // Unknown numbers are kept as written.
        assert_eq!(
            stored_links(&adapter, &doc.id, link::DEPENDS_ON),
            vec!["018-foo", "188-bar", "999"]
        );
        assert_eq!(
            stored_links(&adapter, &doc.id, link::PARENT),
            vec!["018-foo"]
        );

        adapter
            .update(
                &doc.id,
                &UpdateRequest {
                    replace_links: Some(depends_on(&["188"])),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(
            stored_links(&adapter, &doc.id, link::DEPENDS_ON),
            vec!["188-bar"]
        );
    }

    #[test]
    fn ambiguous_link_number_is_rejected() {
        let tmp = TempDir::new().unwrap();
        write_spec(tmp.path(), "018-foo", "planned", None);
        write_spec(tmp.path(), "018-copy", "planned", None);
        write_spec(tmp.path(), "001-example-feature", "planned", None);
        let adapter = MarkdownAdapter::new(tmp.path());

        let err = adapter
            .update(
                "001-example-feature",
                &UpdateRequest {
                    replace_links: Some(depends_on(&["018"])),
                    ..Default::default()
                },
            )
            .unwrap_err();
        assert!(matches!(err, AdapterError::InvalidField { .. }), "{err:?}");
        assert!(stored_links(&adapter, "001-example-feature", link::DEPENDS_ON).is_empty());
    }

    #[test]
    fn resolve_link_target_by_id_or_unique_number() {
        let doc = |id: &str| SpecDoc {
            id: id.to_string(),
            title: id.to_string(),
            schema_id: String::new(),
            fields: Default::default(),
            links: Vec::new(),
            created_at: None,
            updated_at: None,
            url: None,
            raw: None,
        };
        let docs = vec![doc("018-foo"), doc("188-bar"), doc("020-a"), doc("020-b")];
        let id = |t: &str| resolve_link_target(t, &docs).map(|d| d.id.as_str());
        assert_eq!(id("018-foo"), Some("018-foo"));
        assert_eq!(id("18"), Some("018-foo"));
        assert_eq!(id("188"), Some("188-bar"));
        assert_eq!(id("8"), None);
        assert_eq!(id("20"), None, "shared number resolves to nothing");
        assert_eq!(id("020-a"), Some("020-a"));
        assert_eq!(id("foo"), None);
    }

    #[test]
    fn link_target_matches_full_id_or_exact_bare_number() {
        assert!(link_target_matches("006-base", "006-base"));
        assert!(link_target_matches("006", "006-base"));
        assert!(link_target_matches("6", "006-base"));
        assert!(!link_target_matches("0060", "006-base"));
        assert!(!link_target_matches("06-base", "006-base"));
        assert!(!link_target_matches("006-other", "006-base"));
        assert!(!link_target_matches("", "006-base"));
        // A spec id without a number only matches by full id.
        assert!(!link_target_matches("6", "base"));
        assert!(link_target_matches("base", "base"));
    }

    #[test]
    fn get_by_number_returns_exact_spec_and_rejects_ambiguous() {
        let tmp = TempDir::new().unwrap();
        write_spec(tmp.path(), "018-foo", "planned", None);
        write_spec(tmp.path(), "188-bar", "planned", None);
        let adapter = MarkdownAdapter::new(tmp.path());

        assert_eq!(adapter.get("18").unwrap().id, "018-foo");
        assert_eq!(adapter.get("188").unwrap().id, "188-bar");
        assert!(matches!(
            adapter.get("8"),
            Err(AdapterError::NotFound(id)) if id == "8"
        ));
        assert_eq!(adapter.spec_dir("18").unwrap(), tmp.path().join("018-foo"));
        assert!(matches!(
            adapter.spec_dir("8"),
            Err(AdapterError::NotFound(_))
        ));

        write_spec(tmp.path(), "018-baz", "planned", None);
        match adapter.get("18") {
            Err(AdapterError::InvalidField { reason, .. }) => {
                assert!(reason.contains("018-baz, 018-foo"), "{reason}");
            }
            other => panic!("expected InvalidField, got {other:?}"),
        }
        assert!(matches!(
            adapter.spec_dir("18"),
            Err(AdapterError::InvalidField { .. })
        ));
    }

    #[test]
    fn schema_declares_all_fields() {
        let tmp = TempDir::new().unwrap();
        let adapter = MarkdownAdapter::new(tmp.path());
        let schema = adapter.schema();
        assert_eq!(schema.id, SCHEMA_ID);
        assert_eq!(
            schema.key_for_semantic(semantic::STATUS),
            Some(field::STATUS)
        );
        assert_eq!(
            schema.key_for_semantic(semantic::PRIORITY),
            Some(field::PRIORITY)
        );
        assert_eq!(
            schema.key_for_semantic(semantic::ASSIGNEE),
            Some(field::ASSIGNEE)
        );
        assert_eq!(
            schema.key_for_semantic(semantic::DUE_DATE),
            Some(field::DUE)
        );
    }

    #[test]
    fn list_filters_archived_by_default() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-first", "planned", Some("high"));
        write_spec(&specs, "002-gone", "archived", None);

        let adapter = MarkdownAdapter::new(&specs);
        let docs = adapter.list(&ListFilter::default()).unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].id, "001-first");
        assert_eq!(docs[0].field_str(field::STATUS), Some("planned"));
        assert_eq!(docs[0].field_str(field::PRIORITY), Some("high"));

        let with_archived = adapter
            .list(&ListFilter {
                include_archived: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(with_archived.len(), 2);
    }

    #[test]
    fn get_returns_matching_doc() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "007-target", "in-progress", None);

        let adapter = MarkdownAdapter::new(&specs);
        let doc = adapter.get("007-target").unwrap();
        assert_eq!(doc.id, "007-target");
        assert_eq!(doc.title, "Test 007-target");
        assert_eq!(doc.field_str(field::STATUS), Some("in-progress"));
    }

    #[test]
    fn get_not_found() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        let adapter = MarkdownAdapter::new(&specs);
        assert!(matches!(
            adapter.get("nope").unwrap_err(),
            AdapterError::NotFound(_)
        ));
    }

    #[test]
    fn create_round_trips_fields_and_links() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        let adapter = MarkdownAdapter::new(&specs);

        let mut fields = HashMap::new();
        fields.insert(field::STATUS.into(), FieldValue::from("planned"));
        fields.insert(field::PRIORITY.into(), FieldValue::from("high"));
        fields.insert(
            field::TAGS.into(),
            FieldValue::from(vec!["a".to_string(), "b".to_string()]),
        );

        let doc = adapter
            .create(&CreateRequest {
                slug: Some("cool-feature".into()),
                title: "Cool Feature".into(),
                schema_id: None,
                fields,
                links: vec![ItemLink {
                    link_type: link::DEPENDS_ON.into(),
                    target_id: "001-foundation".into(),
                    target_title: None,
                }],
            })
            .unwrap();

        assert!(doc.id.contains("cool-feature"));
        assert_eq!(doc.field_str(field::STATUS), Some("planned"));
        assert!(doc
            .links
            .iter()
            .any(|l| { l.link_type == link::DEPENDS_ON && l.target_id == "001-foundation" }));
    }

    #[test]
    fn create_rejects_wrong_schema_id() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        let adapter = MarkdownAdapter::new(&specs);

        let err = adapter
            .create(&CreateRequest {
                slug: None,
                title: "Test".into(),
                schema_id: Some("leanspec:github".into()),
                fields: HashMap::new(),
                links: vec![],
            })
            .unwrap_err();
        assert!(matches!(err, AdapterError::ConfigError(_)));
    }

    #[test]
    fn update_changes_status_and_tags() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-test", "planned", None);

        let adapter = MarkdownAdapter::new(&specs);
        let mut fields = HashMap::new();
        fields.insert(field::STATUS.into(), FieldValue::from("in-progress"));
        fields.insert(
            field::TAGS.into(),
            FieldValue::from(vec!["alpha".to_string()]),
        );
        let doc = adapter
            .update(
                "001-test",
                &UpdateRequest {
                    fields,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(doc.field_str(field::STATUS), Some("in-progress"));
        assert_eq!(
            doc.field(field::TAGS).and_then(|v| v.as_strings()),
            Some(&["alpha".to_string()][..]),
        );
    }

    #[test]
    fn create_and_update_accept_single_element_strings_for_enums() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        let adapter = MarkdownAdapter::new(&specs);

        let mut fields = HashMap::new();
        fields.insert(
            field::STATUS.into(),
            FieldValue::Strings(vec!["planned".into()]),
        );
        fields.insert(
            field::PRIORITY.into(),
            FieldValue::Strings(vec!["high".into()]),
        );
        let doc = adapter
            .create(&CreateRequest {
                slug: Some("example-feature".into()),
                title: "Example Feature".into(),
                schema_id: None,
                fields,
                links: vec![],
            })
            .unwrap();
        assert_eq!(doc.field_str(field::STATUS), Some("planned"));
        assert_eq!(doc.field_str(field::PRIORITY), Some("high"));

        let mut fields = HashMap::new();
        fields.insert(
            field::STATUS.into(),
            FieldValue::Strings(vec!["in-progress".into()]),
        );
        fields.insert(
            field::PRIORITY.into(),
            FieldValue::Strings(vec!["low".into()]),
        );
        let doc = adapter
            .update(
                &doc.id,
                &UpdateRequest {
                    fields,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(doc.field_str(field::STATUS), Some("in-progress"));
        assert_eq!(doc.field_str(field::PRIORITY), Some("low"));
    }

    #[test]
    fn update_rejects_unsupported_enum_shapes_and_values() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-test", "planned", None);
        let adapter = MarkdownAdapter::new(&specs);

        let cases = [
            FieldValue::Strings(vec!["planned".into(), "complete".into()]),
            FieldValue::Strings(vec![]),
            FieldValue::Bool(true),
            FieldValue::from("not-a-status"),
        ];
        for value in cases {
            let mut fields = HashMap::new();
            fields.insert(field::STATUS.into(), value.clone());
            let err = adapter
                .update(
                    "001-test",
                    &UpdateRequest {
                        fields,
                        ..Default::default()
                    },
                )
                .unwrap_err();
            assert!(
                matches!(err, AdapterError::InvalidField { .. }),
                "{value:?} -> {err:?}"
            );
        }
        let doc = adapter.get("001-test").unwrap();
        assert_eq!(doc.field_str(field::STATUS), Some("planned"));
    }

    #[test]
    fn create_and_update_reject_bad_status_and_priority() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-test", "planned", Some("low"));
        let adapter = MarkdownAdapter::new(&specs);

        let bad = [
            (field::STATUS, FieldValue::from("not-a-status")),
            (field::STATUS, FieldValue::Strings(vec![])),
            (field::PRIORITY, FieldValue::from("urgent-ish")),
            (
                field::PRIORITY,
                FieldValue::Strings(vec!["low".into(), "high".into()]),
            ),
            (field::PRIORITY, FieldValue::Number(1.0)),
        ];
        for (key, value) in bad {
            let mut fields = HashMap::new();
            fields.insert(key.to_string(), value.clone());

            let err = adapter
                .create(&CreateRequest {
                    slug: Some("example-feature".into()),
                    title: "Example Feature".into(),
                    schema_id: None,
                    fields: fields.clone(),
                    links: vec![],
                })
                .unwrap_err();
            assert!(
                matches!(err, AdapterError::InvalidField { .. }),
                "create {key}={value:?} -> {err:?}"
            );

            let err = adapter
                .update(
                    "001-test",
                    &UpdateRequest {
                        fields,
                        ..Default::default()
                    },
                )
                .unwrap_err();
            assert!(
                matches!(err, AdapterError::InvalidField { .. }),
                "update {key}={value:?} -> {err:?}"
            );
        }

        // Nothing was created and the existing spec is unchanged.
        let docs = adapter.list(&ListFilter::default()).unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].field_str(field::STATUS), Some("planned"));
        assert_eq!(docs[0].field_str(field::PRIORITY), Some("low"));
    }

    #[test]
    fn update_with_unchanged_values_does_not_touch_the_file() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-example-feature", "planned", None);
        write_spec(&specs, "018-foo", "planned", None);
        let readme = specs.join("001-example-feature").join("README.md");
        let adapter = MarkdownAdapter::new(&specs);

        let depends_on_018 = || UpdateRequest {
            replace_links: Some(vec![ItemLink {
                link_type: link::DEPENDS_ON.into(),
                target_id: "018-foo".into(),
                target_title: None,
            }]),
            ..Default::default()
        };
        adapter
            .update("001-example-feature", &depends_on_018())
            .unwrap();
        let after_add = std::fs::read_to_string(&readme).unwrap();
        assert!(after_add.contains("updated_at"), "{after_add}");

        // Re-adding the relationship, and re-sending the current status and
        // title, must leave the file byte-for-byte unchanged.
        adapter
            .update("001-example-feature", &depends_on_018())
            .unwrap();
        let mut fields = HashMap::new();
        fields.insert(field::STATUS.into(), FieldValue::from("planned"));
        let doc = adapter
            .update(
                "001-example-feature",
                &UpdateRequest {
                    title: Some(adapter.get("001-example-feature").unwrap().title),
                    fields,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(doc.field_str(field::STATUS), Some("planned"));
        assert_eq!(std::fs::read_to_string(&readme).unwrap(), after_add);
    }

    #[test]
    fn title_only_update_still_bumps_updated_at() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-example-feature", "planned", None);
        let readme = specs.join("001-example-feature").join("README.md");
        let adapter = MarkdownAdapter::new(&specs);

        let updated_at = || {
            let text = std::fs::read_to_string(&readme).unwrap();
            text.lines()
                .find(|l| l.starts_with("updated_at:"))
                .map(str::to_string)
        };
        assert_eq!(updated_at(), None);

        adapter
            .update(
                "001-example-feature",
                &UpdateRequest {
                    title: Some("Renamed Feature".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        let text = std::fs::read_to_string(&readme).unwrap();
        assert!(text.contains("# Renamed Feature"), "{text}");
        assert!(updated_at().is_some(), "{text}");
        // The new heading replaces the old one instead of stacking on it.
        let headings: Vec<&str> = text.lines().filter(|l| l.starts_with("# ")).collect();
        assert_eq!(headings, vec!["# Renamed Feature"], "{text}");
        assert!(text.contains("Body."), "{text}");
    }

    #[test]
    fn extended_field_edit_keeps_one_heading_and_bumps_updated_at() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        let dir = specs.join("001-example-feature");
        std::fs::create_dir_all(&dir).unwrap();
        let readme = dir.join("README.md");
        // Blank lines between the frontmatter and the heading.
        std::fs::write(
            &readme,
            "---\nstatus: planned\ncreated: '2025-01-01'\n---\n\n\n\n# Example Feature\n\nBody.\n",
        )
        .unwrap();
        let adapter = MarkdownAdapter::new(&specs);

        let mut fields = HashMap::new();
        fields.insert(field::REVIEWER.into(), FieldValue::from("someone"));
        adapter
            .update(
                "001-example-feature",
                &UpdateRequest {
                    fields,
                    ..Default::default()
                },
            )
            .unwrap();

        let text = std::fs::read_to_string(&readme).unwrap();
        let headings: Vec<&str> = text.lines().filter(|l| l.starts_with("# ")).collect();
        assert_eq!(headings, vec!["# Example Feature"], "{text}");
        assert!(text.contains("reviewer: someone"), "{text}");
        assert!(text.contains("updated_at:"), "{text}");
        assert!(text.contains("Body."), "{text}");
    }

    #[test]
    fn body_without_heading_is_kept_on_rename() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        let dir = specs.join("001-example-feature");
        std::fs::create_dir_all(&dir).unwrap();
        let readme = dir.join("README.md");
        std::fs::write(
            &readme,
            "---\nstatus: planned\ncreated: '2025-01-01'\n---\n\nFirst paragraph.\n",
        )
        .unwrap();
        let adapter = MarkdownAdapter::new(&specs);

        adapter
            .update(
                "001-example-feature",
                &UpdateRequest {
                    title: Some("Example Feature".into()),
                    ..Default::default()
                },
            )
            .unwrap();

        let text = std::fs::read_to_string(&readme).unwrap();
        assert!(text.contains("# Example Feature"), "{text}");
        assert!(text.contains("First paragraph."), "{text}");
    }

    #[test]
    fn update_rejects_unknown_field() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-test", "planned", None);

        let adapter = MarkdownAdapter::new(&specs);
        let mut fields = HashMap::new();
        fields.insert("totally-fake-key".into(), FieldValue::from("yes"));
        let err = adapter
            .update(
                "001-test",
                &UpdateRequest {
                    fields,
                    ..Default::default()
                },
            )
            .unwrap_err();
        assert!(matches!(err, AdapterError::InvalidField { .. }));
    }

    #[test]
    fn update_writes_extended_frontmatter_fields() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-test", "planned", None);

        let adapter = MarkdownAdapter::new(&specs);
        let mut fields = HashMap::new();
        fields.insert(field::REVIEWER.into(), FieldValue::from("alice"));
        fields.insert(field::ISSUE.into(), FieldValue::from("#42"));
        fields.insert(field::BREAKING.into(), FieldValue::Bool(true));
        fields.insert(field::DUE.into(), FieldValue::from("2026-06-01"));

        let doc = adapter
            .update(
                "001-test",
                &UpdateRequest {
                    fields,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(doc.field_str(field::REVIEWER), Some("alice"));
        assert_eq!(doc.field_str(field::ISSUE), Some("#42"));
        assert_eq!(
            doc.field(field::BREAKING).and_then(|v| v.as_bool()),
            Some(true)
        );
        assert_eq!(doc.field_str(field::DUE), Some("2026-06-01"));
    }

    #[test]
    fn update_content_preserves_title() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-test", "planned", None);

        let adapter = MarkdownAdapter::new(&specs);
        let mut fields = HashMap::new();
        fields.insert(
            field::CONTENT.into(),
            FieldValue::from("## Overview\n\nNew content."),
        );
        let doc = adapter
            .update(
                "001-test",
                &UpdateRequest {
                    fields,
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(doc.title, "Test 001-test");
        assert!(doc
            .field_str(field::CONTENT)
            .unwrap_or("")
            .contains("## Overview"));
    }

    #[test]
    fn update_renames_via_title() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-test", "planned", None);

        let adapter = MarkdownAdapter::new(&specs);
        let doc = adapter
            .update(
                "001-test",
                &UpdateRequest {
                    title: Some("Renamed Title".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(doc.title, "Renamed Title");
    }

    #[test]
    fn clear_removes_field() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-test", "planned", None);

        let adapter = MarkdownAdapter::new(&specs);

        // First set a field.
        let mut fields = HashMap::new();
        fields.insert(field::ISSUE.into(), FieldValue::from("#99"));
        adapter
            .update(
                "001-test",
                &UpdateRequest {
                    fields,
                    ..Default::default()
                },
            )
            .unwrap();

        // Then clear it.
        let doc = adapter
            .update(
                "001-test",
                &UpdateRequest {
                    clear: vec![field::ISSUE.into()],
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(doc.field(field::ISSUE).is_none());
    }

    #[test]
    fn delete_archives() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-test", "planned", None);

        let adapter = MarkdownAdapter::new(&specs);
        adapter.delete("001-test").unwrap();
        let doc = adapter.get("001-test").unwrap();
        assert_eq!(doc.field_str(field::STATUS), Some("archived"));
    }

    #[test]
    fn search_finds_by_keyword() {
        let tmp = TempDir::new().unwrap();
        let specs = tmp.path().join("specs");
        std::fs::create_dir_all(&specs).unwrap();
        write_spec(&specs, "001-auth", "planned", None);
        write_spec(&specs, "002-cli", "planned", None);

        let adapter = MarkdownAdapter::new(&specs);
        let hits = adapter
            .search("auth", &SearchOptions::default().with_limit(10))
            .unwrap();
        assert!(hits.iter().any(|h| h.id == "001-auth"));
    }
}

#[cfg(test)]
mod compliance {
    use super::*;
    use crate::adapter_compliance_tests;
    use crate::adapters::test_harness::ComplianceOptions;
    use tempfile::TempDir;

    fn make_markdown_adapter() -> (MarkdownAdapter, TempDir) {
        let dir = TempDir::new().expect("tempdir");
        let specs = dir.path().join("specs");
        std::fs::create_dir_all(&specs).expect("create specs dir");
        let adapter = MarkdownAdapter::new(specs);
        (adapter, dir)
    }

    fn markdown_options() -> ComplianceOptions {
        ComplianceOptions {
            status_active: "planned".into(),
            status_alt: "in-progress".into(),
            delete_is_archive: true,
            supports_links: true,
            link_type: link::DEPENDS_ON.into(),
            link_target: "001-foundation".into(),
            ..ComplianceOptions::default()
        }
    }

    adapter_compliance_tests!(make_markdown_adapter, markdown_options());
}
