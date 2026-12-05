//! Rel command — markdown-only.
//!
//! Views and edits hierarchy (`parent`) and dependency (`depends_on`) links
//! through the adapter. Targets are resolved to full spec ids, and a target
//! that matches no spec is refused. Writes go through `Adapter::update`.

use crate::commands::shared::{require_markdown_project, resolve_adapter};
use colored::Colorize;
use leanspec_core::adapters::markdown::link::{DEPENDS_ON, PARENT};
use leanspec_core::adapters::markdown::{doc_to_spec_info, resolve_link_target, SpecInfo};
use leanspec_core::adapters::{Adapter, AdapterError, ListFilter};
use leanspec_core::model::{ItemLink, SpecDoc, UpdateRequest};
use leanspec_core::{validate_dependency_addition, validate_parent_assignment};
use std::error::Error;
use std::path::PathBuf;

const ACTION_VIEW: &str = "view";
const ACTION_ADD: &str = "add";
const ACTION_REMOVE: &str = "rm";
const ACTION_REMOVE_ALIAS: &str = "remove";

pub struct RelArgs {
    pub args: Vec<String>,
    pub parent: Option<String>,
    pub children: Vec<String>,
    pub depends_on: Vec<String>,
}

pub fn run(specs_dir: &str, rel_args: RelArgs, output_format: &str) -> Result<(), Box<dyn Error>> {
    require_markdown_project("rel")?;
    let (action, spec) = parse_action_and_spec(&rel_args.args)?;
    let adapter = resolve_adapter(specs_dir)?;

    match action.as_str() {
        ACTION_VIEW => view_relationships(adapter.as_ref(), &spec, output_format),
        ACTION_ADD => update_relationships(adapter.as_ref(), &spec, rel_args, true),
        ACTION_REMOVE | ACTION_REMOVE_ALIAS => {
            update_relationships(adapter.as_ref(), &spec, rel_args, false)
        }
        _ => Err(format!("Unknown action: {action}").into()),
    }
}

fn parse_action_and_spec(args: &[String]) -> Result<(String, String), Box<dyn Error>> {
    let Some(first) = args.first() else {
        return Err("Usage: leanspec rel <spec> OR leanspec rel <action> <spec>".into());
    };
    let action = match first.as_str() {
        ACTION_VIEW | ACTION_ADD | ACTION_REMOVE | ACTION_REMOVE_ALIAS => first.clone(),
        _ => ACTION_VIEW.to_string(),
    };
    let spec = if action == ACTION_VIEW && args.len() == 1 {
        first.clone()
    } else {
        args.get(1)
            .cloned()
            .ok_or("Spec is required for this action")?
    };
    Ok((action, spec))
}

fn all_specs(adapter: &dyn Adapter) -> Result<Vec<SpecDoc>, AdapterError> {
    adapter.list(&ListFilter {
        include_archived: true,
        ..Default::default()
    })
}

/// Link targets of `link_type`, resolved to spec ids where possible.
fn resolved_targets(doc: &SpecDoc, link_type: &str, all: &[SpecDoc]) -> Vec<String> {
    doc.links
        .iter()
        .filter(|l| l.link_type == link_type)
        .map(|l| {
            resolve_link_target(&l.target_id, all)
                .map(|d| d.id.clone())
                .unwrap_or_else(|| l.target_id.clone())
        })
        .collect()
}

fn view_relationships(
    adapter: &dyn Adapter,
    spec: &str,
    output_format: &str,
) -> Result<(), Box<dyn Error>> {
    let doc = adapter.get(spec)?;
    let all = all_specs(adapter)?;

    let parent = resolved_targets(&doc, PARENT, &all).into_iter().next();
    let mut children: Vec<String> = all
        .iter()
        .filter(|d| resolved_targets(d, PARENT, &all).contains(&doc.id))
        .map(|d| d.id.clone())
        .collect();
    children.sort();
    let depends_on = resolved_targets(&doc, DEPENDS_ON, &all);
    let mut required_by: Vec<String> = all
        .iter()
        .filter(|d| d.id != doc.id && resolved_targets(d, DEPENDS_ON, &all).contains(&doc.id))
        .map(|d| d.id.clone())
        .collect();
    required_by.sort();

    if output_format == "json" {
        let output = serde_json::json!({
            "spec": doc.id,
            "title": doc.title,
            "hierarchy": {
                "parent": parent,
                "children": children,
            },
            "dependencies": {
                "depends_on": depends_on,
                "required_by": required_by,
            }
        });
        println!("{}", serde_json::to_string_pretty(&output)?);
        return Ok(());
    }

    println!();
    println!("# Relationships for {}", doc.title.bold().cyan());
    println!();
    println!("{}", "Hierarchy".bold());
    match &parent {
        Some(parent) => println!("├── Parent: {}", parent.cyan()),
        None => println!("├── Parent: (none)"),
    }
    print_list("└── Children", "    ├── ", &children);
    println!();
    println!("{}", "Dependencies".bold());
    print_list("├── Depends On", "│   ├── ", &depends_on);
    print_list("└── Required By", "    ├── ", &required_by);

    Ok(())
}

fn print_list(label: &str, prefix: &str, items: &[String]) {
    if items.is_empty() {
        println!("{label}: (none)");
    } else {
        println!("{label}:");
        for item in items {
            println!("{prefix}{}", item.cyan());
        }
    }
}

/// Resolve a user-given target to a spec id; a missing spec is an error.
fn resolve_existing(
    adapter: &dyn Adapter,
    target: &str,
    role: &str,
) -> Result<String, Box<dyn Error>> {
    match adapter.get(target) {
        Ok(doc) => Ok(doc.id),
        Err(AdapterError::NotFound(_)) => Err(format!("{role} spec not found: {target}").into()),
        Err(e) => Err(e.into()),
    }
}

/// Specs as the relationship validators expect them: ids as paths, and
/// `parent` / `depends_on` resolved to ids, so bare-number links count.
fn working_specs(all: &[SpecDoc]) -> Vec<SpecInfo> {
    all.iter()
        .map(|doc| {
            let mut info = doc_to_spec_info(doc, PathBuf::new(), Some(String::new()));
            info.frontmatter.parent = resolved_targets(doc, PARENT, all).into_iter().next();
            info.frontmatter.depends_on = resolved_targets(doc, DEPENDS_ON, all);
            info
        })
        .collect()
}

/// A spec pair uses hierarchy or dependency, never both.
fn check_no_dependency_between(
    child: &str,
    parent: &str,
    specs: &[SpecInfo],
) -> Result<(), Box<dyn Error>> {
    let depends = |from: &str, to: &str| {
        specs
            .iter()
            .any(|s| s.path == from && s.frontmatter.depends_on.iter().any(|d| d == to))
    };
    for (from, to) in [(child, parent), (parent, child)] {
        if depends(from, to) {
            return Err(format!(
                "Cannot set parent - specs already have a dependency relationship:\n  \
                 {from} depends on {to}, so {parent} cannot also be the parent of {child}\n  \
                 Use hierarchy (parent/child) OR dependency, not both for same spec pair."
            )
            .into());
        }
    }
    Ok(())
}

fn set_parent(specs: &mut [SpecInfo], child: &str, parent: Option<String>) {
    if let Some(info) = specs.iter_mut().find(|s| s.path == child) {
        info.frontmatter.parent = parent;
    }
}

/// `doc`'s links with the parent link replaced (or removed for `None`).
fn links_with_parent(doc: &SpecDoc, parent: Option<String>) -> Vec<ItemLink> {
    let mut links: Vec<ItemLink> = doc
        .links
        .iter()
        .filter(|l| l.link_type != PARENT)
        .cloned()
        .collect();
    if let Some(target_id) = parent {
        links.push(ItemLink {
            link_type: PARENT.to_string(),
            target_id,
            target_title: None,
        });
    }
    links
}

fn update_relationships(
    adapter: &dyn Adapter,
    spec: &str,
    rel_args: RelArgs,
    is_add: bool,
) -> Result<(), Box<dyn Error>> {
    let doc = adapter.get(spec)?;
    let all = all_specs(adapter)?;
    let mut working = working_specs(&all);

    if rel_args.parent.is_none() && rel_args.children.is_empty() && rel_args.depends_on.is_empty() {
        return Err("No relationship changes specified".into());
    }

    // Plan every change and validate it before writing anything.
    let mut new_parent: Option<Option<String>> = None;
    if let Some(parent) = &rel_args.parent {
        if is_add {
            if parent.is_empty() {
                return Err("Parent spec is required for add".into());
            }
            let parent_id = resolve_existing(adapter, parent, "Parent")?;
            validate_parent_assignment(&doc.id, &parent_id, &working)?;
            check_no_dependency_between(&doc.id, &parent_id, &working)?;
            set_parent(&mut working, &doc.id, Some(parent_id.clone()));
            new_parent = Some(Some(parent_id));
        } else {
            set_parent(&mut working, &doc.id, None);
            new_parent = Some(None);
        }
    }

    let mut depends_on = resolved_targets(&doc, DEPENDS_ON, &all);
    let mut deps_changed = false;
    for dep in &rel_args.depends_on {
        if is_add {
            let dep_id = resolve_existing(adapter, dep, "Dependency")?;
            if depends_on.contains(&dep_id) {
                continue;
            }
            validate_dependency_addition(&doc.id, &dep_id, &working)?;
            depends_on.push(dep_id.clone());
            if let Some(info) = working.iter_mut().find(|s| s.path == doc.id) {
                info.frontmatter.depends_on.push(dep_id);
            }
        } else {
            // Removing never needs the target to exist: a dangling link can
            // be removed by the text it was written as.
            let dep_id = resolve_link_target(dep, &all).map(|d| d.id.clone());
            depends_on.retain(|d| d != dep && Some(d) != dep_id.as_ref());
        }
        deps_changed = true;
    }

    let mut child_updates: Vec<(String, Option<String>)> = Vec::new();
    for child in &rel_args.children {
        let child_id = resolve_existing(adapter, child, "Child")?;
        if is_add {
            validate_parent_assignment(&child_id, &doc.id, &working)?;
            check_no_dependency_between(&child_id, &doc.id, &working)?;
            set_parent(&mut working, &child_id, Some(doc.id.clone()));
            child_updates.push((child_id, Some(doc.id.clone())));
        } else {
            let current = working
                .iter()
                .find(|s| s.path == child_id)
                .and_then(|s| s.frontmatter.parent.clone());
            if current.as_deref() != Some(doc.id.as_str()) {
                return Err(format!("{child_id} is not a child of {}", doc.id).into());
            }
            set_parent(&mut working, &child_id, None);
            child_updates.push((child_id, None));
        }
    }

    if new_parent.is_some() || deps_changed {
        let parent = match new_parent {
            Some(p) => p,
            None => resolved_targets(&doc, PARENT, &all).into_iter().next(),
        };
        let mut links = links_with_parent(&doc, parent);
        links.retain(|l| l.link_type != DEPENDS_ON);
        links.extend(depends_on.into_iter().map(|target_id| ItemLink {
            link_type: DEPENDS_ON.to_string(),
            target_id,
            target_title: None,
        }));
        adapter.update(
            &doc.id,
            &UpdateRequest {
                replace_links: Some(links),
                ..Default::default()
            },
        )?;
    }

    for (child_id, parent) in child_updates {
        let child = adapter.get(&child_id)?;
        adapter.update(
            &child_id,
            &UpdateRequest {
                replace_links: Some(links_with_parent(&child, parent)),
                ..Default::default()
            },
        )?;
    }

    println!(
        "{} Updated relationships for {}",
        "✓".green(),
        doc.id.cyan()
    );
    Ok(())
}
