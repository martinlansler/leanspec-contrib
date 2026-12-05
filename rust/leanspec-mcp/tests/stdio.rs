//! Tests that drive the `leanspec-mcp` binary over stdin/stdout, to check
//! the JSON-RPC envelope rules the stdio loop owns.

use std::io::Write;
use std::process::{Command, Stdio};

use serde_json::{json, Value};
use tempfile::TempDir;

/// Send `lines` to a fresh server in an empty markdown project and return
/// every reply line, parsed.
fn exchange(lines: &[&str]) -> Vec<Value> {
    let tmp = TempDir::new().unwrap();
    std::fs::create_dir_all(tmp.path().join("specs")).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_leanspec-mcp"))
        .current_dir(tmp.path())
        .env_remove("LEANSPEC_SPECS_DIR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start leanspec-mcp");
    {
        let mut stdin = child.stdin.take().unwrap();
        for line in lines {
            writeln!(stdin, "{line}").unwrap();
        }
    }
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success(),
        "server failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("bad reply {l}: {e}")))
        .collect()
}

#[test]
fn notifications_get_no_reply() {
    let replies = exchange(&[
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":1}}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#,
    ]);
    let ids: Vec<&Value> = replies.iter().map(|r| &r["id"]).collect();
    assert_eq!(ids, vec![&json!(1), &json!(2)], "replies: {replies:?}");
}

#[test]
fn request_with_null_id_still_gets_a_reply() {
    let replies = exchange(&[r#"{"jsonrpc":"2.0","id":null,"method":"tools/list"}"#]);
    assert_eq!(replies.len(), 1, "replies: {replies:?}");
    assert_eq!(replies[0].get("id"), Some(&Value::Null));
    assert!(replies[0]["result"]["tools"].is_array());
}

#[test]
fn parse_error_reply_carries_null_id() {
    let replies = exchange(&["{not json"]);
    assert_eq!(replies.len(), 1, "replies: {replies:?}");
    assert_eq!(replies[0].get("id"), Some(&Value::Null));
    assert_eq!(replies[0]["error"]["code"], -32700);
}

#[test]
fn request_of_wrong_shape_is_invalid_and_keeps_its_id() {
    let replies = exchange(&[
        r#"{"jsonrpc":"2.0","id":3}"#,
        r#"{"jsonrpc":"2.0","id":"a","method":7}"#,
        r#"{"jsonrpc":"2.0","id":{"x":1},"method":"tools/list"}"#,
        r#"[{"jsonrpc":"2.0","id":4,"method":"tools/list"}]"#,
    ]);
    let got: Vec<(Value, Value)> = replies
        .iter()
        .map(|r| (r["id"].clone(), r["error"]["code"].clone()))
        .collect();
    assert_eq!(
        got,
        vec![
            (json!(3), json!(-32600)),
            (json!("a"), json!(-32600)),
            (Value::Null, json!(-32600)),
            (Value::Null, json!(-32600)),
        ],
        "replies: {replies:?}"
    );
}
