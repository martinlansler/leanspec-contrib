//! End-to-end tests for the MCP server against the markdown adapter.
//!
//! These tests build an in-memory `ServerState` over a temp specs directory,
//! drive the same `handle_request` entry point the stdio loop uses, and
//! assert on the JSON-RPC envelope plus the structured result payload.

use std::path::PathBuf;
use std::sync::Arc;

use leanspec_core::adapters::markdown::MarkdownAdapter;
use leanspec_core::adapters::{
    Adapter, AdapterCapabilities, AdapterError, ListFilter, SearchHit, SearchOptions,
};
use leanspec_core::model::{
    CreateRequest, EnumOption, FieldDef, FieldDisplay, FieldKind, ItemLink, SpecDoc, SpecSchema,
    UpdateRequest,
};
use leanspec_mcp::{
    handle_request,
    protocol::{McpRequest, McpResponse},
    state::ServerState,
};
use serde_json::{json, Value};
use tempfile::TempDir;
use tokio::runtime::Runtime;

fn rt() -> Runtime {
    Runtime::new().expect("tokio runtime")
}

fn markdown_state(tmp: &TempDir) -> Arc<ServerState> {
    let specs_dir = tmp.path().join("specs");
    std::fs::create_dir_all(&specs_dir).unwrap();
    let adapter = MarkdownAdapter::new(&specs_dir);
    ServerState::with_adapter(Box::new(adapter), tmp.path().to_path_buf(), specs_dir)
}

fn parse_request(method: &str, params: Value, id: u64) -> McpRequest {
    let raw = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    });
    serde_json::from_value(raw).expect("valid request envelope")
}

fn call_tool(state: Arc<ServerState>, name: &str, arguments: Value) -> McpResponse {
    let req = parse_request(
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
        1,
    );
    rt().block_on(handle_request(state, req))
}

fn structured(resp: &McpResponse) -> &Value {
    resp.result
        .as_ref()
        .and_then(|r| r.get("structuredContent"))
        .expect("response missing structuredContent")
}

fn error_code(resp: &McpResponse) -> String {
    resp.error
        .as_ref()
        .and_then(|e| e.data.as_ref())
        .and_then(|d| d.get("errorCode"))
        .and_then(|c| c.as_str())
        .unwrap_or("")
        .to_string()
}

#[test]
fn initialize_returns_protocol_version() {
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);

    let req = parse_request("initialize", json!({}), 1);
    let resp = rt().block_on(handle_request(state, req));

    let result = resp.result.expect("initialize result");
    assert_eq!(result["protocolVersion"], "2024-11-05");
    assert_eq!(result["serverInfo"]["name"], "leanspec-mcp");
}

#[test]
fn tools_list_advertises_core_and_markdown_only_tools() {
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);

    let req = parse_request("tools/list", json!({}), 2);
    let resp = rt().block_on(handle_request(state, req));

    let tools = resp.result.as_ref().unwrap()["tools"]
        .as_array()
        .unwrap()
        .clone();
    let names: Vec<String> = tools
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();

    for required in &[
        "list_specs",
        "get_spec",
        "create_spec",
        "update_spec",
        "search_specs",
        "get_schema",
        "get_capabilities",
        "reload_schema",
        "validate_spec",
        "get_dependencies",
        "get_stats",
    ] {
        assert!(
            names.iter().any(|n| n == required),
            "missing tool {required}"
        );
    }
}

#[test]
fn create_spec_input_schema_includes_status_enum_constraint() {
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);

    let req = parse_request("tools/list", json!({}), 3);
    let resp = rt().block_on(handle_request(state, req));

    let tools = resp.result.unwrap()["tools"].as_array().unwrap().clone();
    let create = tools
        .iter()
        .find(|t| t["name"] == "create_spec")
        .expect("create_spec tool");
    let status_prop = create["inputSchema"]["properties"]["status"]
        .as_object()
        .expect("status property on create_spec inputSchema");
    let values: Vec<&str> = status_prop["enum"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(values.contains(&"planned"), "{:?}", values);
    assert!(values.contains(&"in-progress"), "{:?}", values);
    assert!(values.contains(&"complete"), "{:?}", values);
}

#[test]
fn list_specs_returns_existing_specs() {
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);

    // Seed one spec via the adapter directly.
    let mut req = CreateRequest {
        slug: None,
        title: "First Feature".into(),
        schema_id: None,
        fields: Default::default(),
        links: vec![],
    };
    req.fields.insert(
        "status".into(),
        leanspec_core::model::FieldValue::Strings(vec!["planned".into()]),
    );
    state.adapter().create(&req).expect("create seed spec");

    let resp = call_tool(Arc::clone(&state), "list_specs", json!({}));
    let s = structured(&resp);
    assert_eq!(s["count"], 1);
    assert_eq!(s["specs"][0]["title"], "First Feature");
}

#[test]
fn get_schema_returns_full_field_definitions() {
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);

    let resp = call_tool(state, "get_schema", json!({}));
    let s = structured(&resp);
    assert_eq!(s["id"], "leanspec:markdown");
    let fields = s["fields"].as_array().expect("fields array");
    let status_field = fields
        .iter()
        .find(|f| f["key"] == "status")
        .expect("status field present");
    // Enum kind exposes its options.
    let options = status_field["kind"]["options"]
        .as_array()
        .expect("enum options on status field");
    let values: Vec<&str> = options
        .iter()
        .map(|o| o["value"].as_str().unwrap())
        .collect();
    assert!(values.contains(&"planned"));
}

#[test]
fn create_spec_with_invalid_status_returns_validation_error() {
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);

    let resp = call_tool(
        state,
        "create_spec",
        json!({
            "title": "Bad Status",
            "status": "not-a-real-status"
        }),
    );
    assert!(
        resp.error.is_some(),
        "expected error, got {:?}",
        resp.result
    );
    assert_eq!(error_code(&resp), "VALIDATION_FAILED");
}

fn field_value<'a>(doc: &'a Value, key: &str) -> &'a Value {
    &doc["fields"][key]["value"]
}

fn readme(tmp: &TempDir, id: &str) -> String {
    std::fs::read_to_string(tmp.path().join("specs").join(id).join("README.md"))
        .expect("spec README on disk")
}

#[test]
fn create_spec_persists_status_and_priority() {
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);

    let resp = call_tool(
        Arc::clone(&state),
        "create_spec",
        json!({
            "title": "Example Feature",
            "status": "planned",
            "priority": "high"
        }),
    );
    assert!(resp.error.is_none(), "{:?}", resp.error);
    let created = structured(&resp);
    assert_eq!(field_value(created, "status"), "planned");
    assert_eq!(field_value(created, "priority"), "high");
    let id = created["id"].as_str().unwrap().to_string();

    // Re-read through a fresh tool call and from disk to prove persistence.
    let resp = call_tool(Arc::clone(&state), "get_spec", json!({ "id": id }));
    let fetched = structured(&resp);
    assert_eq!(field_value(fetched, "status"), "planned");
    assert_eq!(field_value(fetched, "priority"), "high");
    let file = readme(&tmp, &id);
    assert!(file.contains("status: planned"), "{file}");
    assert!(file.contains("priority: high"), "{file}");
}

#[test]
fn update_spec_persists_status_and_priority() {
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);

    let resp = call_tool(
        Arc::clone(&state),
        "create_spec",
        json!({ "title": "Example Feature", "status": "planned" }),
    );
    let id = structured(&resp)["id"].as_str().unwrap().to_string();

    let resp = call_tool(
        Arc::clone(&state),
        "update_spec",
        json!({ "id": id, "status": "in-progress", "priority": "critical" }),
    );
    assert!(resp.error.is_none(), "{:?}", resp.error);
    let updated = structured(&resp);
    assert_eq!(field_value(updated, "status"), "in-progress");
    assert_eq!(field_value(updated, "priority"), "critical");

    let resp = call_tool(Arc::clone(&state), "get_spec", json!({ "id": id }));
    let fetched = structured(&resp);
    assert_eq!(field_value(fetched, "status"), "in-progress");
    assert_eq!(field_value(fetched, "priority"), "critical");
    let file = readme(&tmp, &id);
    assert!(file.contains("status: in-progress"), "{file}");
    assert!(file.contains("priority: critical"), "{file}");
}

#[test]
fn update_spec_with_invalid_enum_value_errors_and_leaves_file_untouched() {
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);

    let resp = call_tool(
        Arc::clone(&state),
        "create_spec",
        json!({ "title": "Example Feature", "status": "planned" }),
    );
    let id = structured(&resp)["id"].as_str().unwrap().to_string();
    let before = readme(&tmp, &id);

    for args in [
        json!({ "id": id, "status": "not-a-real-status" }),
        json!({ "id": id, "priority": "urgent-ish" }),
        json!({ "id": id, "status": ["planned", "complete"] }),
    ] {
        let resp = call_tool(Arc::clone(&state), "update_spec", args.clone());
        assert!(resp.error.is_some(), "expected error for {args}");
        assert_eq!(error_code(&resp), "VALIDATION_FAILED", "{args}");
    }
    assert_eq!(readme(&tmp, &id), before);
}

#[test]
fn validate_spec_accepts_single_select_enum_fields() {
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);

    let resp = call_tool(
        Arc::clone(&state),
        "create_spec",
        json!({
            "title": "Example Feature",
            "status": "planned",
            "priority": "high"
        }),
    );
    assert!(resp.error.is_none(), "{:?}", resp.error);
    let id = structured(&resp)["id"].as_str().unwrap().to_string();

    // One spec by id, then the whole project: both must be clean.
    for args in [json!({ "id": id }), json!({})] {
        let resp = call_tool(Arc::clone(&state), "validate_spec", args);
        assert!(resp.error.is_none(), "{:?}", resp.error);
        let report = structured(&resp);
        assert_eq!(report["checked"], 1, "{report}");
        assert_eq!(report["valid"], true, "{report}");
        assert_eq!(report["total_errors"], 0, "{report}");
    }
}

#[test]
fn validate_spec_accepts_free_form_assignee() {
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);
    let dir = tmp.path().join("specs").join("001-example-feature");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("README.md"),
        "---\nstatus: planned\ncreated: '2026-01-01'\nassignee: someone\n---\n\n# Example Feature\n",
    )
    .unwrap();

    let resp = call_tool(Arc::clone(&state), "validate_spec", json!({}));
    assert!(resp.error.is_none(), "{:?}", resp.error);
    let report = structured(&resp);
    assert_eq!(report["checked"], 1, "{report}");
    // assignee allows custom values, so a free-form name is valid.
    assert_eq!(report["valid"], true, "{report}");
}

#[test]
fn validate_spec_on_non_markdown_adapter_is_refused() {
    let tmp = TempDir::new().unwrap();
    let specs_dir = tmp.path().join("specs");
    std::fs::create_dir_all(&specs_dir).unwrap();
    let adapter: Box<dyn Adapter> = Box::new(FakeRemoteAdapter::new());
    let state = ServerState::with_adapter(adapter, tmp.path().to_path_buf(), specs_dir);

    let resp = call_tool(state, "validate_spec", json!({}));
    assert!(resp.error.is_some());
    assert_eq!(error_code(&resp), "ADAPTER_NOT_SUPPORTED");
}

#[test]
fn list_specs_routes_through_active_adapter() {
    // Sanity test for the adapter agnosticism claim: with the fake remote
    // adapter, list_specs should return whatever the fake gave us, not
    // markdown specs from any directory.
    let tmp = TempDir::new().unwrap();
    let specs_dir = tmp.path().join("specs");
    std::fs::create_dir_all(&specs_dir).unwrap();
    let adapter: Box<dyn Adapter> =
        Box::new(FakeRemoteAdapter::with_specs(vec![("42", "Remote spec")]));
    let state = ServerState::with_adapter(adapter, tmp.path().to_path_buf(), specs_dir);

    let resp = call_tool(state, "list_specs", json!({}));
    let s = structured(&resp);
    assert_eq!(s["count"], 1);
    assert_eq!(s["specs"][0]["id"], "42");
    assert_eq!(s["specs"][0]["title"], "Remote spec");
}

#[test]
fn reload_schema_tool_is_dispatchable() {
    // reload_schema goes through `AdapterRegistry::from_project()` which
    // reads from cwd; we only assert the tool is wired into the dispatcher
    // and produces a valid JSON-RPC response (success or error envelope).
    // Real reload behaviour is covered indirectly by the registry tests.
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);

    let resp = call_tool(state, "reload_schema", json!({}));
    let envelope_ok = resp.result.is_some() || resp.error.is_some();
    assert!(envelope_ok, "reload_schema must return a JSON-RPC envelope");
}

#[test]
fn get_capabilities_reports_active_adapter_name() {
    let tmp = TempDir::new().unwrap();
    let state = markdown_state(&tmp);

    let resp = call_tool(state, "get_capabilities", json!({}));
    let s = structured(&resp);
    assert_eq!(s["name"], "markdown");
    assert_eq!(s["supports_create"], true);
}

// ── Test fixtures ────────────────────────────────────────────────────────────

struct FakeRemoteAdapter {
    capabilities: AdapterCapabilities,
    schema: SpecSchema,
    specs: Vec<SpecDoc>,
}

impl FakeRemoteAdapter {
    fn new() -> Self {
        Self::with_specs(vec![])
    }

    fn with_specs(specs: Vec<(&'static str, &'static str)>) -> Self {
        let docs: Vec<SpecDoc> = specs
            .into_iter()
            .map(|(id, title)| SpecDoc {
                id: id.into(),
                title: title.into(),
                schema_id: "fake:remote".into(),
                fields: Default::default(),
                links: vec![],
                created_at: None,
                updated_at: None,
                url: None,
                raw: None,
            })
            .collect();

        Self {
            capabilities: AdapterCapabilities {
                name: "fake-remote".into(),
                supports_create: false,
                supports_update: false,
                supports_delete: false,
                supports_search: false,
                supports_webhooks: false,
                default_schema: "fake:remote".into(),
            },
            schema: SpecSchema {
                id: "fake:remote".into(),
                name: "Fake Remote".into(),
                extends: None,
                fields: vec![FieldDef {
                    key: "status".into(),
                    label: "Status".into(),
                    kind: FieldKind::Enum {
                        options: vec![
                            EnumOption::simple("open", "Open"),
                            EnumOption::simple("closed", "Closed"),
                        ],
                        multi: false,
                        allow_custom: false,
                        dynamic: false,
                    },
                    display: FieldDisplay::Inline,
                    required: false,
                    semantic: Some("status".into()),
                    ai_hint: Some("Issue state.".into()),
                    placeholder: None,
                }],
                link_types: vec![],
            },
            specs: docs,
        }
    }
}

impl Adapter for FakeRemoteAdapter {
    fn capabilities(&self) -> &AdapterCapabilities {
        &self.capabilities
    }

    fn schema(&self) -> &SpecSchema {
        &self.schema
    }

    fn list(&self, _filter: &ListFilter) -> Result<Vec<SpecDoc>, AdapterError> {
        Ok(self.specs.clone())
    }

    fn get(&self, id: &str) -> Result<SpecDoc, AdapterError> {
        self.specs
            .iter()
            .find(|d| d.id == id)
            .cloned()
            .ok_or_else(|| AdapterError::NotFound(id.into()))
    }

    fn create(&self, _req: &CreateRequest) -> Result<SpecDoc, AdapterError> {
        Err(AdapterError::NotSupported {
            adapter: "fake-remote".into(),
            operation: "create".into(),
        })
    }

    fn update(&self, _id: &str, _req: &UpdateRequest) -> Result<SpecDoc, AdapterError> {
        Err(AdapterError::NotSupported {
            adapter: "fake-remote".into(),
            operation: "update".into(),
        })
    }

    fn delete(&self, _id: &str) -> Result<(), AdapterError> {
        Err(AdapterError::NotSupported {
            adapter: "fake-remote".into(),
            operation: "delete".into(),
        })
    }

    fn search(&self, _query: &str, _opts: &SearchOptions) -> Result<Vec<SearchHit>, AdapterError> {
        Ok(vec![])
    }
}

// Silence warnings for unused imports that the test compiler can't see in all
// paths.
#[allow(dead_code)]
fn _unused(_: PathBuf, _: ItemLink) {}

fn write_raw_spec(tmp: &TempDir, id: &str, depends_on: &[&str]) {
    let dir = tmp.path().join("specs").join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let deps = if depends_on.is_empty() {
        String::new()
    } else {
        let items: String = depends_on.iter().map(|d| format!("  - '{d}'\n")).collect();
        format!("depends_on:\n{items}")
    };
    std::fs::write(
        dir.join("README.md"),
        format!("---\nstatus: planned\ncreated: '2025-01-01'\n{deps}---\n\n# {id}\n\nBody.\n"),
    )
    .unwrap();
}

#[test]
fn get_dependencies_lists_dependents_by_number_or_full_id() {
    let tmp = TempDir::new().unwrap();
    write_raw_spec(&tmp, "006-base", &[]);
    write_raw_spec(&tmp, "007-uses-full-id", &["006-base"]);
    write_raw_spec(&tmp, "008-uses-bare-number", &["006"]);
    write_raw_spec(&tmp, "0060-longer-number", &[]);
    write_raw_spec(&tmp, "009-uses-other", &["0060-longer-number"]);
    let state = markdown_state(&tmp);

    for asked in ["006", "6", "006-base"] {
        let resp = call_tool(state.clone(), "get_dependencies", json!({ "id": asked }));
        let out = structured(&resp);
        let mut dependents: Vec<&str> = out["dependents"]
            .as_array()
            .unwrap_or_else(|| panic!("no dependents for {asked}: {out}"))
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        dependents.sort_unstable();
        assert_eq!(
            dependents,
            vec!["007-uses-full-id", "008-uses-bare-number"],
            "asked for {asked}"
        );
        assert_eq!(out["id"], "006-base", "asked for {asked}");
    }
}

#[test]
fn get_dependencies_ignores_bare_number_shared_by_two_specs() {
    let tmp = TempDir::new().unwrap();
    write_raw_spec(&tmp, "006-a", &[]);
    write_raw_spec(&tmp, "006-b", &[]);
    write_raw_spec(&tmp, "007-uses-bare-number", &["006"]);
    write_raw_spec(&tmp, "008-uses-full-id", &["006-a"]);
    let state = markdown_state(&tmp);

    let deps = |id: &str| {
        let resp = call_tool(state.clone(), "get_dependencies", json!({ "id": id }));
        structured(&resp)["dependents"].clone()
    };
    assert_eq!(deps("006-a"), json!(["008-uses-full-id"]));
    assert_eq!(deps("006-b"), json!([]));
}

fn archive_raw_spec(tmp: &TempDir, id: &str) {
    let path = tmp.path().join("specs").join(id).join("README.md");
    let text = std::fs::read_to_string(&path).unwrap();
    let archived = text.replace("status: planned", "status: archived");
    assert_ne!(archived, text, "{id} has no `status: planned` to archive");
    std::fs::write(&path, archived).unwrap();
}

#[test]
fn get_dependencies_counts_archived_specs() {
    let tmp = TempDir::new().unwrap();
    write_raw_spec(&tmp, "006-base", &[]);
    write_raw_spec(&tmp, "007-archived-user", &["006-base"]);
    archive_raw_spec(&tmp, "007-archived-user");
    write_raw_spec(&tmp, "009-target", &[]);
    write_raw_spec(&tmp, "009-old", &[]);
    archive_raw_spec(&tmp, "009-old");
    write_raw_spec(&tmp, "010-uses-shared-number", &["009"]);
    let state = markdown_state(&tmp);

    let deps = |id: &str| {
        let resp = call_tool(state.clone(), "get_dependencies", json!({ "id": id }));
        structured(&resp)["dependents"].clone()
    };
    // An archived spec that depends on 006 is still a dependent.
    assert_eq!(deps("006-base"), json!(["007-archived-user"]));
    // 009 is shared with an archived spec, so the bare number is ambiguous
    // and points at neither, as in `leanspec deps`.
    assert_eq!(deps("009-target"), json!([]));
}

#[test]
fn get_dependencies_resolves_links_and_skips_self() {
    let tmp = TempDir::new().unwrap();
    write_raw_spec(&tmp, "006-base", &[]);
    write_raw_spec(&tmp, "009-target", &[]);
    write_raw_spec(&tmp, "009-old", &[]);
    archive_raw_spec(&tmp, "009-old");
    write_raw_spec(&tmp, "011-self", &["011", "6", "009", "404"]);
    let state = markdown_state(&tmp);

    let resp = call_tool(state, "get_dependencies", json!({ "id": "011" }));
    let out = structured(&resp);
    // Bare numbers become full ids; an ambiguous (009) or missing (404)
    // target is returned as written.
    assert_eq!(
        out["depends_on"],
        json!(["011-self", "006-base", "009", "404"])
    );
    // The self-link does not make the spec its own dependent.
    assert_eq!(out["dependents"], json!([]));
}

#[test]
fn validate_spec_warns_about_links_to_missing_or_ambiguous_specs() {
    let tmp = TempDir::new().unwrap();
    write_raw_spec(&tmp, "006-base", &[]);
    write_raw_spec(&tmp, "009-target", &[]);
    write_raw_spec(&tmp, "009-old", &[]);
    archive_raw_spec(&tmp, "009-old");
    write_raw_spec(&tmp, "010-client", &["6", "404", "009"]);
    write_raw_spec(&tmp, "011-clean", &["006-base"]);
    // A parent that doesn't exist.
    write_raw_spec(&tmp, "012-orphan", &[]);
    let orphan = tmp.path().join("specs/012-orphan/README.md");
    let text = std::fs::read_to_string(&orphan).unwrap();
    std::fs::write(&orphan, text.replacen("---\n", "---\nparent: '500'\n", 1)).unwrap();
    // An archived spec with a broken link: not checked without an id.
    write_raw_spec(&tmp, "013-old-client", &["404"]);
    archive_raw_spec(&tmp, "013-old-client");
    let state = markdown_state(&tmp);

    let resp = call_tool(Arc::clone(&state), "validate_spec", json!({ "id": "010" }));
    let report = structured(&resp);
    // Link problems are warnings, as in `leanspec validate`.
    assert_eq!(report["valid"], true, "{report}");
    assert_eq!(report["results"][0]["errors"], json!([]), "{report}");
    assert_eq!(
        report["results"][0]["warnings"],
        json!([
            "depends_on '404' matches no spec",
            "depends_on '009' is ambiguous: matches 009-old, 009-target"
        ]),
        "{report}"
    );

    // The whole project: archived specs are not checked, but their numbers
    // still make `009` ambiguous.
    let resp = call_tool(Arc::clone(&state), "validate_spec", json!({}));
    let report = structured(&resp);
    let warned: Vec<(String, Value)> = report["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| !r["warnings"].as_array().unwrap().is_empty())
        .map(|r| (r["id"].as_str().unwrap().to_string(), r["warnings"].clone()))
        .collect();
    assert_eq!(
        warned,
        vec![
            (
                "010-client".to_string(),
                json!([
                    "depends_on '404' matches no spec",
                    "depends_on '009' is ambiguous: matches 009-old, 009-target"
                ])
            ),
            (
                "012-orphan".to_string(),
                json!(["parent '500' matches no spec"])
            ),
        ],
        "{report}"
    );
    assert_eq!(report["checked"], 5, "{report}");
    assert_eq!(report["total_warnings"], 3, "{report}");
    assert_eq!(report["valid"], true, "{report}");
}

/// Appends about `tokens` tokens of filler to a spec written by `write_raw_spec`.
fn grow_raw_spec(tmp: &TempDir, id: &str, tokens: usize) {
    let path = tmp.path().join("specs").join(id).join("README.md");
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str(&"lorem ipsum dolor sit amet ".repeat(tokens / 5));
    std::fs::write(&path, text).unwrap();
}

#[test]
fn validate_spec_checks_size_with_the_cli_limits() {
    let tmp = TempDir::new().unwrap();
    write_raw_spec(&tmp, "018-foo", &[]);
    write_raw_spec(&tmp, "019-medium", &[]);
    grow_raw_spec(&tmp, "019-medium", 4_200);
    write_raw_spec(&tmp, "020-big", &[]);
    grow_raw_spec(&tmp, "020-big", 6_000);
    let state = markdown_state(&tmp);

    // Above 5,000 tokens: an error, so the spec is invalid.
    let resp = call_tool(Arc::clone(&state), "validate_spec", json!({ "id": "020" }));
    let report = structured(&resp);
    assert_eq!(report["valid"], false, "{report}");
    let errors = report["results"][0]["errors"].as_array().unwrap();
    assert_eq!(errors.len(), 1, "{report}");
    let error = errors[0].as_str().unwrap();
    assert!(
        error.starts_with("[length] Spec has ") && error.contains("exceeds maximum of 5000"),
        "{report}"
    );

    // Above 3,500: a warning, and the spec stays valid.
    let resp = call_tool(Arc::clone(&state), "validate_spec", json!({ "id": "019" }));
    let report = structured(&resp);
    assert_eq!(report["valid"], true, "{report}");
    assert_eq!(report["results"][0]["errors"], json!([]), "{report}");
    let warnings = report["results"][0]["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{report}");
    assert!(
        warnings[0]
            .as_str()
            .unwrap()
            .starts_with("[length] Spec has "),
        "{report}"
    );

    // The whole project: only the two large specs are flagged.
    let resp = call_tool(Arc::clone(&state), "validate_spec", json!({}));
    let report = structured(&resp);
    assert_eq!(report["valid"], false, "{report}");
    assert_eq!(report["total_errors"], 1, "{report}");
    assert_eq!(report["total_warnings"], 1, "{report}");
    let small = report["results"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == "018-foo")
        .unwrap();
    assert_eq!(small["errors"], json!([]), "{report}");
    assert_eq!(small["warnings"], json!([]), "{report}");
}
