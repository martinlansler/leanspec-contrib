//! Check command — markdown-only.
//!
//! Reports spec numbers shared by several specs (an error, so CI can gate
//! on it) and gaps in the numbering (informational). Archived specs count:
//! their numbers are still taken.

use crate::commands::shared::{require_markdown_project, resolve_adapter};
use colored::Colorize;
use leanspec_core::adapters::ListFilter;
use std::collections::BTreeMap;
use std::error::Error;

pub fn run(specs_dir: &str, fix: bool, output_format: &str) -> Result<(), Box<dyn Error>> {
    require_markdown_project("check")?;
    let adapter = resolve_adapter(specs_dir)?;
    let specs = adapter.list(&ListFilter {
        include_archived: true,
        ..Default::default()
    })?;

    // Group spec ids by their number prefix
    let mut by_number: BTreeMap<u32, Vec<String>> = BTreeMap::new();
    for spec in &specs {
        if let Some(num) = extract_spec_number(&spec.id) {
            by_number.entry(num).or_default().push(spec.id.clone());
        }
    }
    for ids in by_number.values_mut() {
        ids.sort();
    }
    let mut max_number = by_number.keys().next_back().copied().unwrap_or(0);

    // Conflicts: several specs with the same number
    let conflicts: Vec<(u32, Vec<String>)> = by_number
        .iter()
        .filter(|(_, ids)| ids.len() > 1)
        .map(|(num, ids)| (*num, ids.clone()))
        .collect();

    // Gaps in the sequence
    let gaps: Vec<u32> = (1..=max_number)
        .filter(|i| !by_number.contains_key(i))
        .collect();

    if output_format == "json" {
        #[derive(serde::Serialize)]
        struct Output {
            total_specs: usize,
            max_number: u32,
            conflicts: Vec<Conflict>,
            gaps: Vec<u32>,
            has_issues: bool,
        }

        #[derive(serde::Serialize)]
        struct Conflict {
            number: u32,
            specs: Vec<String>,
        }

        let output = Output {
            total_specs: specs.len(),
            max_number,
            conflicts: conflicts
                .iter()
                .map(|(num, ids)| Conflict {
                    number: *num,
                    specs: ids.clone(),
                })
                .collect(),
            gaps: gaps.clone(),
            has_issues: !conflicts.is_empty() || !gaps.is_empty(),
        };

        println!("{}", serde_json::to_string_pretty(&output)?);
        return conflicts_result(&conflicts);
    }

    println!();
    println!("{}", "Spec Sequence Check".bold());
    println!("{}", "═".repeat(40).dimmed());
    println!();

    println!("Total specs: {}", specs.len().to_string().cyan());
    println!("Number range: 1 - {}", max_number.to_string().cyan());
    println!();

    // Report conflicts
    if conflicts.is_empty() {
        println!("{} No sequence conflicts found", "✓".green());
    } else {
        println!("{} {} conflicts found:", "✗".red(), conflicts.len());
        println!();

        for (num, ids) in &conflicts {
            println!(
                "  Number {}: {} specs",
                num.to_string().red().bold(),
                ids.len()
            );
            for id in ids {
                println!("    - {}", id.yellow());
            }
        }

        if fix {
            println!();
            println!("{}", "Fixing conflicts...".cyan());

            // Renumber conflicting specs
            for (num, ids) in &conflicts {
                // Keep the first one, renumber others
                for id in ids.iter().skip(1) {
                    let new_num = max_number + 1;
                    max_number += 1;

                    // Actually rename (just show what would happen)
                    let new_id = id.replacen(&format!("{:03}", num), &format!("{:03}", new_num), 1);
                    println!("  Would rename: {} → {}", id.yellow(), new_id.green());
                }
            }

            println!();
            println!("{}", "Run without --fix to see changes only".dimmed());
        }
    }

    println!();

    // Report gaps (just informational)
    if gaps.is_empty() {
        println!("{} No gaps in sequence", "✓".green());
    } else {
        let gap_count = gaps.len();
        let shown: Vec<String> = gaps
            .iter()
            .take(if gap_count <= 10 { gap_count } else { 5 })
            .map(|n| n.to_string())
            .collect();
        if gap_count <= 10 {
            println!(
                "{} {} gaps in sequence: {}",
                "ℹ".blue(),
                gap_count,
                shown.join(", ")
            );
        } else {
            println!(
                "{} {} gaps in sequence (e.g., {}...)",
                "ℹ".blue(),
                gap_count,
                shown.join(", ")
            );
        }
    }

    println!();

    conflicts_result(&conflicts)
}

fn conflicts_result(conflicts: &[(u32, Vec<String>)]) -> Result<(), Box<dyn Error>> {
    if conflicts.is_empty() {
        Ok(())
    } else {
        Err("Sequence conflicts found".into())
    }
}

/// Number prefix of a spec id's last path segment (`018-foo` → 18).
fn extract_spec_number(id: &str) -> Option<u32> {
    let name = id.rsplit('/').next().unwrap_or(id);
    name.split('-').next().and_then(|s| s.parse().ok())
}
