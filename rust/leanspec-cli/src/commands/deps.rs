//! Deps command — markdown-only.
//!
//! Walks `depends_on` links through the adapter. Upstream is what a spec
//! depends on; downstream is what depends on it. Links stored as a bare
//! number count when exactly one spec has that number.

use crate::commands::shared::{field_str, require_markdown_project, resolve_adapter, status_emoji};
use colored::Colorize;
use leanspec_core::adapters::markdown::link::DEPENDS_ON;
use leanspec_core::adapters::markdown::resolve_link_target;
use leanspec_core::adapters::ListFilter;
use leanspec_core::model::{semantic, SpecDoc, SpecSchema};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::error::Error;

pub fn run(
    specs_dir: &str,
    spec: &str,
    depth: usize,
    upstream: bool,
    downstream: bool,
    output_format: &str,
) -> Result<(), Box<dyn Error>> {
    require_markdown_project("deps")?;
    let adapter = resolve_adapter(specs_dir)?;
    let schema = adapter.schema().clone();
    let root = adapter.get(spec)?;
    let all = adapter.list(&ListFilter {
        include_archived: true,
        ..Default::default()
    })?;

    let graph = Graph::new(&all);
    let upstream_ids = if downstream {
        Vec::new()
    } else {
        graph.walk(&root.id, depth, &graph.depends_on)
    };
    let downstream_ids = if upstream {
        Vec::new()
    } else {
        graph.walk(&root.id, depth, &graph.required_by)
    };
    let by_id = |id: &String| all.iter().find(|d| &d.id == id);
    let upstream_specs: Vec<&SpecDoc> = upstream_ids.iter().filter_map(by_id).collect();
    let downstream_specs: Vec<&SpecDoc> = downstream_ids.iter().filter_map(by_id).collect();

    if output_format == "json" {
        let entry = |d: &SpecDoc| {
            serde_json::json!({
                "path": d.id,
                "title": d.title,
                "status": field_str(d, &schema, semantic::STATUS).unwrap_or(""),
            })
        };
        let output = serde_json::json!({
            "spec": entry(&root),
            "depth": depth,
            "upstream": upstream_specs.iter().map(|d| entry(d)).collect::<Vec<_>>(),
            "downstream": downstream_specs.iter().map(|d| entry(d)).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&output)?);
        return Ok(());
    }

    println!("\n{} {}", "Dependency graph for".bold(), root.id.cyan());

    if !downstream {
        print_section("Upstream", &upstream_specs, &schema);
    }
    if !upstream {
        print_section("Downstream", &downstream_specs, &schema);
    }

    Ok(())
}

fn print_section(label: &str, specs: &[&SpecDoc], schema: &SpecSchema) {
    if specs.is_empty() {
        println!("{}", format!("{label}: (none)").dimmed());
        return;
    }
    println!("{}", format!("{label}:").bold());
    for d in specs {
        let status = field_str(d, schema, semantic::STATUS).unwrap_or("");
        println!("  {} {} - {}", status_emoji(status), d.id.cyan(), d.title);
    }
}

/// `depends_on` edges between specs, resolved to spec ids.
struct Graph {
    depends_on: BTreeMap<String, BTreeSet<String>>,
    required_by: BTreeMap<String, BTreeSet<String>>,
}

impl Graph {
    fn new(docs: &[SpecDoc]) -> Self {
        let mut depends_on: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut required_by: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for doc in docs {
            for link in doc.links.iter().filter(|l| l.link_type == DEPENDS_ON) {
                let Some(target) = resolve_link_target(&link.target_id, docs) else {
                    continue;
                };
                if target.id == doc.id {
                    continue;
                }
                depends_on
                    .entry(doc.id.clone())
                    .or_default()
                    .insert(target.id.clone());
                required_by
                    .entry(target.id.clone())
                    .or_default()
                    .insert(doc.id.clone());
            }
        }
        Self {
            depends_on,
            required_by,
        }
    }

    /// Specs reachable from `start` in at most `max_depth` steps, nearest
    /// first, each listed once at its shortest distance.
    fn walk(
        &self,
        start: &str,
        max_depth: usize,
        edges: &BTreeMap<String, BTreeSet<String>>,
    ) -> Vec<String> {
        let mut seen: HashSet<&str> = HashSet::from([start]);
        let mut queue: VecDeque<(&str, usize)> = VecDeque::from([(start, 0)]);
        let mut out = Vec::new();
        while let Some((id, dist)) = queue.pop_front() {
            if dist >= max_depth {
                continue;
            }
            for next in edges.get(id).into_iter().flatten() {
                if seen.insert(next.as_str()) {
                    out.push(next.clone());
                    queue.push_back((next.as_str(), dist + 1));
                }
            }
        }
        out
    }
}
