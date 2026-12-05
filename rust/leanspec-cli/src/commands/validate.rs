//! Validate command — markdown-only.
//!
//! Lists specs through the markdown adapter and runs the file-oriented
//! validators (frontmatter, structure, token count) on each. Parent and dependency links are resolved to
//! spec ids the same way as `deps` and `rel`: a bare number counts when
//! exactly one spec has it.

use crate::commands::shared::{field_str, require_markdown_project, resolve_adapter};
use colored::Colorize;
use leanspec_core::adapters::markdown::link::{DEPENDS_ON, PARENT};
use leanspec_core::adapters::markdown::{
    doc_to_spec_info, link_target_matches, resolve_link_target, SpecInfo,
};
use leanspec_core::adapters::ListFilter;
use leanspec_core::model::{semantic, SpecDoc, SpecSchema};
use leanspec_core::{
    FrontmatterValidator, StructureValidator, TokenCountValidator, ValidationResult,
};
use std::collections::{HashMap, HashSet};
use std::error::Error;
use std::path::PathBuf;

pub fn run(
    specs_dir: &str,
    spec: Option<String>,
    check_deps: bool,
    strict: bool,
    warnings_only: bool,
    output_format: &str,
) -> Result<(), Box<dyn Error>> {
    require_markdown_project("validate")?;
    let adapter = resolve_adapter(specs_dir)?;
    let schema = adapter.schema().clone();
    let all = adapter.list(&ListFilter {
        include_archived: true,
        ..Default::default()
    })?;

    let targets: Vec<&SpecDoc> = match &spec {
        Some(spec) => {
            let id = adapter.get(spec)?.id;
            all.iter().filter(|d| d.id == id).collect()
        }
        None => all.iter().collect(),
    };

    let graph = Links::new(&all);
    let parents_with_active_child: HashSet<&str> = all
        .iter()
        .filter(|d| {
            !matches!(
                field_str(d, &schema, semantic::STATUS),
                Some("complete" | "archived")
            )
        })
        .filter_map(|d| graph.parent.get(&d.id).map(String::as_str))
        .collect();
    let fm_validator = FrontmatterValidator::new();
    let struct_validator = StructureValidator::new();
    let token_validator = TokenCountValidator::new();

    let mut all_results: Vec<ValidationResult> = Vec::new();
    let mut error_count = 0;
    let mut warning_count = 0;

    for doc in &targets {
        let mut result = ValidationResult::new(&doc.id);

        let info = spec_info(doc);
        result.merge(fm_validator.validate(&info));
        result.merge(struct_validator.validate(&info));
        result.merge(token_validator.validate(&info));

        validate_parent(
            doc,
            &all,
            &graph,
            &parents_with_active_child,
            &schema,
            &mut result,
        );
        if check_deps {
            validate_dependencies(doc, &all, &graph, &mut result);
        }

        error_count += result.errors().count();
        warning_count += result.warnings().count();
        if result.has_errors() || result.has_warnings() {
            all_results.push(result);
        }
    }

    if output_format == "json" {
        print_json(&all_results)?;
    } else {
        print_text(&all_results, targets.len());
    }

    if error_count > 0 && !warnings_only {
        Err(format!("{} error(s) found", error_count).into())
    } else if warning_count > 0 && strict {
        Err(format!("{} warning(s) found (strict mode)", warning_count).into())
    } else {
        Ok(())
    }
}

/// The typed markdown view of a spec that the file-oriented validators take.
fn spec_info(doc: &SpecDoc) -> SpecInfo {
    let file_path = doc
        .raw
        .as_ref()
        .and_then(|r| r.get("file_path"))
        .and_then(|p| p.as_str())
        .map(PathBuf::from)
        .unwrap_or_default();
    doc_to_spec_info(doc, file_path, None)
}

/// Parent and dependency links of every spec, resolved to spec ids.
struct Links {
    parent: HashMap<String, String>,
    depends_on: HashMap<String, Vec<String>>,
}

impl Links {
    fn new(docs: &[SpecDoc]) -> Self {
        let mut parent = HashMap::new();
        let mut depends_on: HashMap<String, Vec<String>> = HashMap::new();
        for doc in docs {
            for link in &doc.links {
                let Some(target) = resolve_link_target(&link.target_id, docs) else {
                    continue;
                };
                if link.link_type == PARENT {
                    parent.insert(doc.id.clone(), target.id.clone());
                } else if link.link_type == DEPENDS_ON {
                    depends_on
                        .entry(doc.id.clone())
                        .or_default()
                        .push(target.id.clone());
                }
            }
        }
        Self { parent, depends_on }
    }

    fn has_parent_cycle(&self, id: &str) -> bool {
        let mut seen = HashSet::new();
        let mut current = id;
        while let Some(parent) = self.parent.get(current) {
            if parent == id || !seen.insert(parent.as_str()) {
                return true;
            }
            current = parent;
        }
        false
    }

    /// Whether a dependency cycle can be reached from `id` (the cycle need
    /// not pass through `id` itself), as the pre-migration check reported.
    fn reaches_dependency_cycle(&self, id: &str) -> bool {
        fn visit<'a>(
            links: &'a Links,
            id: &'a str,
            on_path: &mut HashSet<&'a str>,
            done: &mut HashSet<&'a str>,
        ) -> bool {
            if on_path.contains(id) {
                return true;
            }
            if !done.insert(id) {
                return false;
            }
            on_path.insert(id);
            let found = links
                .depends_on
                .get(id)
                .into_iter()
                .flatten()
                .any(|next| visit(links, next, on_path, done));
            on_path.remove(id);
            found
        }
        visit(self, id, &mut HashSet::new(), &mut HashSet::new())
    }
}

/// Why a link target resolved to no spec; `missing` starts the message
/// when no spec matches at all.
fn unresolved_reason(target: &str, docs: &[SpecDoc], missing: &str) -> String {
    let matches: Vec<&str> = docs
        .iter()
        .filter(|d| link_target_matches(target, &d.id))
        .map(|d| d.id.as_str())
        .collect();
    if matches.len() > 1 {
        format!(
            "Ambiguous spec number {target}: matches {}",
            matches.join(", ")
        )
    } else {
        format!("{missing}: {target}")
    }
}

fn validate_parent(
    doc: &SpecDoc,
    all: &[SpecDoc],
    links: &Links,
    parents_with_active_child: &HashSet<&str>,
    schema: &SpecSchema,
    result: &mut ValidationResult,
) {
    if let Some(link) = doc.links.iter().find(|l| l.link_type == PARENT) {
        match links.parent.get(&doc.id) {
            None => {
                let reason = unresolved_reason(&link.target_id, all, "Parent spec not found");
                result.add_warning("parent", reason);
            }
            Some(parent) if parent == &doc.id => {
                result.add_error("parent", "Spec cannot be its own parent");
            }
            Some(_) if links.has_parent_cycle(&doc.id) => {
                result.add_error("parent", "Circular parent relationship detected");
            }
            Some(_) => {}
        }
    }

    if field_str(doc, schema, semantic::STATUS) == Some("complete")
        && parents_with_active_child.contains(doc.id.as_str())
    {
        result.add_warning(
            "parent",
            "Parent marked complete while child specs are still active",
        );
    }
}

fn validate_dependencies(
    doc: &SpecDoc,
    all: &[SpecDoc],
    links: &Links,
    result: &mut ValidationResult,
) {
    for link in doc.links.iter().filter(|l| l.link_type == DEPENDS_ON) {
        if resolve_link_target(&link.target_id, all).is_none() {
            result.add_warning(
                "dependencies",
                unresolved_reason(&link.target_id, all, "References non-existent spec"),
            );
        }
    }
    if links.reaches_dependency_cycle(&doc.id) {
        result.add_error("dependencies", "Circular dependency detected");
    }
}

fn print_json(results: &[ValidationResult]) -> Result<(), Box<dyn Error>> {
    #[derive(serde::Serialize)]
    struct JsonResult {
        spec: String,
        errors: Vec<JsonError>,
    }

    #[derive(serde::Serialize)]
    struct JsonError {
        severity: String,
        category: String,
        message: String,
        line: Option<usize>,
    }

    let output: Vec<_> = results
        .iter()
        .map(|r| JsonResult {
            spec: r.spec_path.clone(),
            errors: r
                .errors
                .iter()
                .map(|i| JsonError {
                    severity: format!("{:?}", i.severity).to_lowercase(),
                    category: i.category.clone(),
                    message: i.message.clone(),
                    line: i.line,
                })
                .collect(),
        })
        .collect();

    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(())
}

fn print_text(results: &[ValidationResult], total_specs: usize) {
    if results.is_empty() {
        println!(
            "{} All {} specs passed validation",
            "✓".green(),
            total_specs
        );
        return;
    }

    let mut total_errors = 0;
    let mut total_warnings = 0;

    for result in results {
        let errors: Vec<_> = result.errors().collect();
        let warnings: Vec<_> = result.warnings().collect();

        if errors.is_empty() && warnings.is_empty() {
            continue;
        }

        println!();
        println!("{}", result.spec_path.cyan().bold());

        for error in &errors {
            total_errors += 1;
            let line_info = error.line.map(|l| format!(":{}", l)).unwrap_or_default();
            println!(
                "  {} [{}{}] {}",
                "✗".red(),
                error.category,
                line_info,
                error.message
            );
        }

        for warning in &warnings {
            total_warnings += 1;
            let line_info = warning.line.map(|l| format!(":{}", l)).unwrap_or_default();
            println!(
                "  {} [{}{}] {}",
                "⚠".yellow(),
                warning.category,
                line_info,
                warning.message
            );
        }
    }

    println!();
    println!(
        "{} specs validated: {} error(s), {} warning(s)",
        total_specs,
        if total_errors > 0 {
            total_errors.to_string().red()
        } else {
            "0".green()
        },
        if total_warnings > 0 {
            total_warnings.to_string().yellow()
        } else {
            "0".green()
        }
    );
}
