//! Tokens command — markdown-only.
//!
//! Counts tokens in one spec, every spec (archived included), or any file.
//! Specs are found through the markdown adapter; an existing file is counted
//! as itself unless it is a spec's README.

use crate::commands::shared::{field_str, require_markdown_project, resolve_adapter};
use colored::Colorize;
use leanspec_core::adapters::{Adapter, AdapterError, ListFilter};
use leanspec_core::compute::TokenCounterOptions;
use leanspec_core::model::{semantic, SpecDoc};
use leanspec_core::{TokenCounter, TokenStatus};
use std::error::Error;
use std::path::{Path, PathBuf};

pub fn run(
    specs_dir: &str,
    path: Option<&str>,
    verbose: bool,
    output_format: &str,
) -> Result<(), Box<dyn Error>> {
    require_markdown_project("tokens")?;
    let adapter = resolve_adapter(specs_dir)?;
    let counter = TokenCounter::new();

    // If no path provided, count all specs
    let Some(path) = path else {
        return count_all_specs(adapter.as_ref(), &counter, verbose, output_format);
    };

    // An existing file is counted as that file, unless it is a spec's own
    // README (found by its folder name), which gets the spec breakdown.
    let path_ref = Path::new(path);
    if path_ref.is_file() {
        let folder = path_ref
            .parent()
            .and_then(Path::file_name)
            .and_then(|n| n.to_str());
        if let Some(Ok(doc)) = folder.map(|f| adapter.get(f)) {
            let readme = spec_file(&doc)?;
            if same_file(&readme, path_ref) {
                return count_spec(&counter, &readme, &doc.id, verbose, output_format);
            }
        }
        return count_file(&counter, path_ref, verbose, output_format);
    }

    // Otherwise it must be a spec reference. An ambiguous spec number or an
    // unreadable spec is reported as such.
    match adapter.get(path) {
        Ok(doc) => count_spec(&counter, &spec_file(&doc)?, &doc.id, verbose, output_format),
        Err(AdapterError::NotFound(_)) => Err(format!("File or spec not found: {}", path).into()),
        Err(e) => Err(e.into()),
    }
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// The README path of a markdown spec, as the adapter records it.
fn spec_file(doc: &SpecDoc) -> Result<PathBuf, Box<dyn Error>> {
    doc.raw
        .as_ref()
        .and_then(|r| r.get("file_path"))
        .and_then(|p| p.as_str())
        .map(PathBuf::from)
        .ok_or_else(|| format!("No file path for spec {}", doc.id).into())
}

fn count_all_specs(
    adapter: &dyn Adapter,
    counter: &TokenCounter,
    _verbose: bool,
    output_format: &str,
) -> Result<(), Box<dyn Error>> {
    let specs = adapter.list(&ListFilter {
        include_archived: true,
        ..Default::default()
    })?;

    if specs.is_empty() {
        if output_format == "json" {
            println!("{{\"total\": 0, \"count\": 0, \"specs\": []}}");
        } else {
            println!("No specs found");
        }
        return Ok(());
    }

    let mut total = 0;
    let mut spec_counts = Vec::new();
    // Specs over the recommended size. The thresholds are per spec, so they
    // are checked for each spec, never for the project total. Archived specs
    // count toward the total but get no advice: nobody will split them.
    let schema = adapter.schema();
    let mut to_split = Vec::new();

    for spec in &specs {
        let content = std::fs::read_to_string(spec_file(spec)?)?;
        let result = counter.count_spec(&content);
        total += result.total;
        let archived = field_str(spec, schema, semantic::STATUS) == Some("archived");
        if !archived && matches!(result.status, TokenStatus::Warning | TokenStatus::Excessive) {
            to_split.push((spec.id.clone(), result.total, result.status));
        }
        spec_counts.push((spec.id.clone(), result.total));
    }

    if output_format == "json" {
        #[derive(serde::Serialize)]
        struct AllTokenOutput {
            total: usize,
            count: usize,
            specs: Vec<SpecCount>,
        }

        #[derive(serde::Serialize)]
        struct SpecCount {
            path: String,
            tokens: usize,
        }

        let output = AllTokenOutput {
            total,
            count: specs.len(),
            specs: spec_counts
                .into_iter()
                .map(|(path, tokens)| SpecCount { path, tokens })
                .collect(),
        };

        println!("{}", serde_json::to_string_pretty(&output)?);
        return Ok(());
    }

    println!();
    println!("{} {}", "📊".bold(), "All Specs Token Count".cyan().bold());
    println!();
    println!(
        "  {}: {} tokens across {} {}",
        "Total".bold(),
        total,
        specs.len(),
        if specs.len() == 1 { "spec" } else { "specs" }
    );

    if !to_split.is_empty() {
        // Largest first.
        to_split.sort_by_key(|s| std::cmp::Reverse(s.1));
        let noun = if to_split.len() == 1 { "spec" } else { "specs" };
        let limit = TokenCounterOptions::default().good_threshold;
        println!();
        println!(
            "  {} {}",
            "💡".yellow(),
            format!(
                "{} {noun} over the recommended size of {limit} tokens:",
                to_split.len()
            )
            .yellow()
        );
        for (id, tokens, status) in &to_split {
            println!("     {id}: {tokens} tokens {status}");
        }
    }

    println!();
    Ok(())
}

fn count_file(
    counter: &TokenCounter,
    path: &Path,
    _verbose: bool,
    output_format: &str,
) -> Result<(), Box<dyn Error>> {
    let content = std::fs::read_to_string(path)?;
    let result = counter.count_file(&content);

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown");

    if output_format == "json" {
        #[derive(serde::Serialize)]
        struct TokenOutput {
            path: String,
            total: usize,
            status: String,
        }

        let output = TokenOutput {
            path: path.to_string_lossy().to_string(),
            total: result.total,
            status: format!("{:?}", result.status),
        };

        println!("{}", serde_json::to_string_pretty(&output)?);
        return Ok(());
    }

    println!();
    println!("{} {}", "📊".bold(), file_name.cyan().bold());
    println!();
    println!(
        "  {}: {} tokens {}",
        "Total".bold(),
        result.total,
        result.status
    );

    if let Some(rec) = counter.recommendation(result.total) {
        println!();
        println!("  {} {}", "💡".yellow(), rec.yellow());
    }

    println!();
    Ok(())
}

fn count_spec(
    counter: &TokenCounter,
    file_path: &Path,
    spec_path: &str,
    verbose: bool,
    output_format: &str,
) -> Result<(), Box<dyn Error>> {
    let full_content = std::fs::read_to_string(file_path)?;
    let result = counter.count_spec(&full_content);

    if output_format == "json" {
        #[derive(serde::Serialize)]
        struct TokenOutput {
            path: String,
            total: usize,
            frontmatter: usize,
            content: usize,
            status: String,
        }

        let output = TokenOutput {
            path: spec_path.to_string(),
            total: result.total,
            frontmatter: result.frontmatter,
            content: result.content,
            status: format!("{:?}", result.status),
        };

        println!("{}", serde_json::to_string_pretty(&output)?);
        return Ok(());
    }

    println!();
    println!("{} {}", "📊".bold(), spec_path.cyan().bold());
    println!();
    println!(
        "  {}: {} tokens {}",
        "Total".bold(),
        result.total,
        result.status
    );

    if verbose {
        println!(
            "  {}: {} tokens",
            "Frontmatter".dimmed(),
            result.frontmatter
        );
        println!("  {}: {} tokens", "Content".dimmed(), result.content);
        println!("  {}: {} tokens", "Title".dimmed(), result.title);
    }

    if let Some(rec) = counter.recommendation(result.total) {
        println!();
        println!("  {} {}", "💡".yellow(), rec.yellow());
    }

    println!();
    Ok(())
}
