//! Tools that only operate against the markdown adapter.
//!
//! The issue thesis: markdown-style invariants (required frontmatter fields,
//! cross-file dependency graphs, token budgets) don't translate cleanly to
//! GitHub Issues or ADO Work Items. Rather than papering over the mismatch,
//! these tools refuse non-markdown projects with `ADAPTER_NOT_SUPPORTED` and
//! point callers at `get_spec` + `get_schema`.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use leanspec_core::adapters::markdown::{
    doc_to_spec_info, field, link_target_matches, resolve_link_target,
};
use leanspec_core::adapters::ListFilter;
use leanspec_core::model::{semantic, FieldValue, SpecDoc};
use leanspec_core::{ErrorSeverity, TokenCountValidator};
use serde_json::{json, Value};

use crate::error::McpToolError;
use crate::protocol::ToolDefinition;
use crate::state::ServerState;

const DEPENDS_ON: &str = "depends_on";
const PARENT: &str = "parent";

pub fn definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "validate_spec".into(),
            description: "Validate a markdown spec against its schema — required fields, \
                          enum values, frontmatter shape (errors) — and its size, with the \
                          limits of `leanspec validate` (a warning above 3,500 tokens, an \
                          error above 5,000). A parent or depends_on link that matches no \
                          spec, or a number several specs share, is a warning. Markdown-only."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": {
                        "type": "string",
                        "description": "Spec id to validate. Omit to validate every spec."
                    }
                },
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "get_dependencies".into(),
            description: "Get the dependency graph for a spec — direct dependencies, dependents, \
                          and parent, as full spec ids (archived specs included). Markdown-only."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": {
                        "type": "string",
                        "description": "Spec id to inspect."
                    }
                },
                "required": ["id"],
                "additionalProperties": false
            }),
        },
        ToolDefinition {
            name: "get_stats".into(),
            description: "Project-wide spec statistics — counts by status, priority, and tags. \
                          Markdown-only."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }),
        },
    ]
}

fn require_markdown(state: &ServerState, tool: &str) -> Result<(), McpToolError> {
    if state.is_markdown() {
        return Ok(());
    }
    Err(McpToolError::NotSupported {
        adapter: state.adapter_name().to_string(),
        reason: format!(
            "tool '{tool}' requires a markdown adapter. Use get_spec and get_schema to \
             explore this project's spec structure."
        ),
    })
}

pub fn validate_spec(state: Arc<ServerState>, args: Value) -> Result<Value, McpToolError> {
    require_markdown(&state, "validate_spec")?;
    let adapter = state.adapter();
    let schema = adapter.schema().clone();

    let target_id = args
        .get("id")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Links are resolved against every spec, archived included, as in
    // `leanspec validate`. Without an id, the non-archived specs are checked
    // (the same rule as the adapter's default list), from one listing.
    let all = adapter.list(&ListFilter {
        include_archived: true,
        ..Default::default()
    })?;
    let docs: Vec<SpecDoc> = match target_id.as_ref() {
        Some(id) => vec![adapter.get(id)?],
        None => all.iter().filter(|d| !is_archived(d)).cloned().collect(),
    };

    let token_validator = TokenCountValidator::new();
    let mut results: Vec<Value> = Vec::with_capacity(docs.len());
    let mut total_errors = 0usize;
    let mut total_warnings = 0usize;

    for doc in &docs {
        let mut errors: Vec<String> = Vec::new();

        for field in &schema.fields {
            if field.required && !doc.fields.contains_key(&field.key) {
                errors.push(format!("missing required field '{}'", field.key));
                continue;
            }
            if let Some(value) = doc.fields.get(&field.key) {
                if let Err(e) = validate_value(&field.kind, value) {
                    errors.push(format!("field '{}': {}", field.key, e));
                }
            }
        }

        // Warnings, as in `leanspec validate`: they don't make a spec invalid.
        let mut warnings = unresolved_links(doc, &all);

        // Size, with the same validator and limits as `leanspec validate`.
        for issue in token_validator.validate(&spec_info(doc)).errors {
            let message = format!("[{}] {}", issue.category, issue.message);
            match issue.severity {
                ErrorSeverity::Error => errors.push(message),
                ErrorSeverity::Warning => warnings.push(message),
                ErrorSeverity::Info => {}
            }
        }

        total_errors += errors.len();
        total_warnings += warnings.len();
        results.push(json!({
            "id": doc.id,
            "title": doc.title,
            "valid": errors.is_empty(),
            "errors": errors,
            "warnings": warnings,
        }));
    }

    Ok(json!({
        "checked": results.len(),
        "valid": total_errors == 0,
        "total_errors": total_errors,
        "total_warnings": total_warnings,
        "results": results,
    }))
}

/// The typed markdown view the file-oriented validators take, as built by
/// `leanspec validate`.
fn spec_info(doc: &SpecDoc) -> leanspec_core::adapters::markdown::SpecInfo {
    let file_path = doc
        .raw
        .as_ref()
        .and_then(|r| r.get("file_path"))
        .and_then(|p| p.as_str())
        .map(PathBuf::from)
        .unwrap_or_default();
    doc_to_spec_info(doc, file_path, None)
}

fn is_archived(doc: &SpecDoc) -> bool {
    matches!(doc.fields.get(field::STATUS), Some(FieldValue::String(s)) if s == "archived")
}

/// One warning per parent or depends_on link that resolves to no spec:
/// missing, or a bare number shared by several specs.
fn unresolved_links(doc: &SpecDoc, all: &[SpecDoc]) -> Vec<String> {
    doc.links
        .iter()
        .filter(|l| l.link_type == PARENT || l.link_type == DEPENDS_ON)
        .filter(|l| resolve_link_target(&l.target_id, all).is_none())
        .map(|l| {
            let matches: Vec<&str> = all
                .iter()
                .filter(|d| link_target_matches(&l.target_id, &d.id))
                .map(|d| d.id.as_str())
                .collect();
            if matches.is_empty() {
                format!("{} '{}' matches no spec", l.link_type, l.target_id)
            } else {
                format!(
                    "{} '{}' is ambiguous: matches {}",
                    l.link_type,
                    l.target_id,
                    matches.join(", ")
                )
            }
        })
        .collect()
}

fn validate_value(
    kind: &leanspec_core::model::FieldKind,
    value: &FieldValue,
) -> Result<(), String> {
    use leanspec_core::model::FieldKind;

    match (kind, value) {
        (FieldKind::Text | FieldKind::LongText, FieldValue::String(_)) => Ok(()),
        (FieldKind::Number, FieldValue::Number(_)) => Ok(()),
        (FieldKind::Bool, FieldValue::Bool(_)) => Ok(()),
        (FieldKind::Timestamp, FieldValue::Timestamp(_)) => Ok(()),
        (
            FieldKind::Enum {
                options,
                multi,
                allow_custom,
                ..
            },
            value,
        ) => {
            // Single-select values are carried as `FieldValue::String` (the
            // shape adapters return on read); a one-element `Strings` is
            // tolerated, matching the markdown adapter's write path.
            // Multi-select values are always `Strings`. Arity is checked
            // before options: two values in a single-select field are
            // invalid even when the field allows custom values.
            let values: &[String] = match value {
                FieldValue::String(s) if !*multi => std::slice::from_ref(s),
                FieldValue::String(_) => {
                    return Err(
                        "multi-select field expects a list of values, got a single string".into(),
                    );
                }
                FieldValue::Strings(v) if *multi || v.len() == 1 => v,
                FieldValue::Strings(v) => {
                    return Err(format!(
                        "single-select field accepts exactly one value, got {}",
                        v.len()
                    ));
                }
                _ => return Err("value type does not match field kind".into()),
            };
            if *allow_custom || options.is_empty() {
                return Ok(());
            }
            for v in values {
                if !options.iter().any(|o| o.value == *v) {
                    return Err(format!("value '{v}' is not a declared option"));
                }
            }
            Ok(())
        }
        (FieldKind::Checklist { .. }, FieldValue::Checklist(_)) => Ok(()),
        (FieldKind::References { .. }, FieldValue::References(_)) => Ok(()),
        _ => Err("value type does not match field kind".into()),
    }
}

pub fn get_dependencies(state: Arc<ServerState>, args: Value) -> Result<Value, McpToolError> {
    require_markdown(&state, "get_dependencies")?;
    let id = args
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| McpToolError::InvalidRequest("missing required field 'id'".into()))?;

    let adapter = state.adapter();
    let doc = adapter.get(id)?;

    // Archived specs count too, as in `leanspec deps`: they still hold
    // links, and a bare number they share with another spec makes that
    // number ambiguous.
    let all = adapter.list(&ListFilter {
        include_archived: true,
        ..Default::default()
    })?;
    // A link target as the full id of the spec it resolves to (by full id,
    // or by a bare number only one spec carries). A target that resolves to
    // nothing (missing or ambiguous) is returned as written.
    let resolved = |target: &str| -> String {
        resolve_link_target(target, &all).map_or_else(|| target.to_string(), |d| d.id.clone())
    };

    let mut direct_deps: Vec<String> = Vec::new();
    let mut parent: Option<String> = None;
    for link in &doc.links {
        match link.link_type.as_str() {
            DEPENDS_ON => direct_deps.push(resolved(&link.target_id)),
            PARENT => parent = Some(resolved(&link.target_id)),
            _ => {}
        }
    }

    // Reverse lookup: which other specs depend on this one? A self-link is
    // skipped, as in `leanspec deps`.
    let points_here =
        |target: &str| resolve_link_target(target, &all).is_some_and(|d| d.id == doc.id);
    let dependents: Vec<&str> = all
        .iter()
        .filter(|d| d.id != doc.id)
        .filter(|d| {
            d.links
                .iter()
                .any(|l| l.link_type == DEPENDS_ON && points_here(&l.target_id))
        })
        .map(|d| d.id.as_str())
        .collect();

    Ok(json!({
        "id": doc.id,
        "parent": parent,
        "depends_on": direct_deps,
        "dependents": dependents,
    }))
}

pub fn get_stats(state: Arc<ServerState>) -> Result<Value, McpToolError> {
    require_markdown(&state, "get_stats")?;
    let adapter = state.adapter();
    let schema = adapter.schema().clone();

    let docs = adapter.list(&ListFilter {
        include_archived: true,
        ..Default::default()
    })?;

    let status_key = schema.key_for_semantic(semantic::STATUS);
    let priority_key = schema.key_for_semantic(semantic::PRIORITY);
    let tags_key = schema.key_for_semantic(semantic::TAGS);

    let mut by_status: HashMap<String, usize> = HashMap::new();
    let mut by_priority: HashMap<String, usize> = HashMap::new();
    let mut tag_counts: HashMap<String, usize> = HashMap::new();
    let mut unique_tags: HashSet<String> = HashSet::new();

    for doc in &docs {
        if let Some(key) = status_key {
            if let Some(FieldValue::String(s)) = doc.fields.get(key) {
                *by_status.entry(s.clone()).or_default() += 1;
            } else if let Some(FieldValue::Strings(s)) = doc.fields.get(key) {
                if let Some(first) = s.first() {
                    *by_status.entry(first.clone()).or_default() += 1;
                }
            }
        }
        if let Some(key) = priority_key {
            if let Some(FieldValue::String(s)) = doc.fields.get(key) {
                *by_priority.entry(s.clone()).or_default() += 1;
            } else if let Some(FieldValue::Strings(s)) = doc.fields.get(key) {
                if let Some(first) = s.first() {
                    *by_priority.entry(first.clone()).or_default() += 1;
                }
            }
        }
        if let Some(key) = tags_key {
            if let Some(FieldValue::Strings(tags)) = doc.fields.get(key) {
                for t in tags {
                    *tag_counts.entry(t.clone()).or_default() += 1;
                    unique_tags.insert(t.clone());
                }
            }
        }
    }

    Ok(json!({
        "total": docs.len(),
        "by_status": by_status,
        "by_priority": by_priority,
        "tags": tag_counts,
        "unique_tags": unique_tags.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::validate_value;
    use leanspec_core::model::{EnumOption, FieldKind, FieldValue};

    fn enum_kind(multi: bool, allow_custom: bool) -> FieldKind {
        FieldKind::Enum {
            options: vec![
                EnumOption::simple("planned", "Planned"),
                EnumOption::simple("complete", "Complete"),
            ],
            multi,
            allow_custom,
            dynamic: false,
        }
    }

    fn strings(values: &[&str]) -> FieldValue {
        FieldValue::Strings(values.iter().map(|s| s.to_string()).collect())
    }

    #[test]
    fn single_select_accepts_string_and_one_element_strings() {
        let kind = enum_kind(false, false);
        assert_eq!(validate_value(&kind, &FieldValue::from("planned")), Ok(()));
        assert_eq!(validate_value(&kind, &strings(&["complete"])), Ok(()));
    }

    #[test]
    fn single_select_rejects_unknown_option_and_wrong_arity() {
        let kind = enum_kind(false, false);
        assert_eq!(
            validate_value(&kind, &FieldValue::from("someday")),
            Err("value 'someday' is not a declared option".into())
        );
        assert_eq!(
            validate_value(&kind, &strings(&["planned", "complete"])),
            Err("single-select field accepts exactly one value, got 2".into())
        );
        assert_eq!(
            validate_value(&kind, &strings(&[])),
            Err("single-select field accepts exactly one value, got 0".into())
        );
    }

    #[test]
    fn single_select_with_custom_values_accepts_any_string() {
        let kind = enum_kind(false, true);
        assert_eq!(validate_value(&kind, &FieldValue::from("someone")), Ok(()));
    }

    #[test]
    fn single_select_with_custom_values_still_rejects_two_values() {
        let kind = enum_kind(false, true);
        assert_eq!(
            validate_value(&kind, &strings(&["someone", "someone-else"])),
            Err("single-select field accepts exactly one value, got 2".into())
        );
    }

    #[test]
    fn multi_select_requires_string_list_of_declared_options() {
        let kind = enum_kind(true, false);
        assert_eq!(
            validate_value(&kind, &strings(&["planned", "complete"])),
            Ok(())
        );
        assert_eq!(validate_value(&kind, &strings(&[])), Ok(()));
        assert_eq!(
            validate_value(&kind, &strings(&["planned", "someday"])),
            Err("value 'someday' is not a declared option".into())
        );
        assert_eq!(
            validate_value(&kind, &FieldValue::from("planned")),
            Err("multi-select field expects a list of values, got a single string".into())
        );
    }

    #[test]
    fn enum_rejects_non_string_values() {
        let kind = enum_kind(false, false);
        assert_eq!(
            validate_value(&kind, &FieldValue::Bool(true)),
            Err("value type does not match field kind".into())
        );
    }
}
