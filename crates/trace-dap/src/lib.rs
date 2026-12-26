#![forbid(unsafe_code)]

pub mod protocol;
pub mod server;
pub mod source_map;
pub mod transport;

pub use server::DapServer;
pub use source_map::{SourceSpan, VylSourceIndex};
pub use transport::{read_dap_message, write_dap_message};

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::io::Cursor;
    use std::path::PathBuf;

    fn frame(v: &Value) -> String {
        let body = serde_json::to_string(v).unwrap();
        format!("Content-Length: {}\r\n\r\n{}", body.len(), body)
    }

    fn parse_all_frames(bytes: &[u8]) -> Vec<Value> {
        let mut cur = Cursor::new(bytes);
        let mut out = Vec::new();
        while let Some(msg) = read_dap_message(&mut cur).unwrap() {
            out.push(serde_json::from_str(&msg).unwrap());
        }
        out
    }

    #[test]
    fn test_dap_full_lifecycle_with_reverse_step() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("ledger.vyltrace");

        let mut input = String::new();
        input.push_str(&frame(
            &json!({"seq": 1, "type": "request", "command": "initialize", "arguments": {}}),
        ));
        input.push_str(&frame(&json!({"seq": 2, "type": "request", "command": "launch", "arguments": {"program": fixture.display().to_string()}})));
        input.push_str(&frame(
            &json!({"seq": 3, "type": "request", "command": "configurationDone", "arguments": {}}),
        ));
        input.push_str(&frame(
            &json!({"seq": 4, "type": "request", "command": "threads", "arguments": {}}),
        ));
        input.push_str(&frame(
            &json!({"seq": 5, "type": "request", "command": "next", "arguments": {"threadId": 9}}),
        ));
        input.push_str(&frame(&json!({"seq": 6, "type": "request", "command": "stackTrace", "arguments": {"threadId": 9}})));
        input.push_str(&frame(
            &json!({"seq": 7, "type": "request", "command": "scopes", "arguments": {"frameId": 2}}),
        ));
        input.push_str(&frame(&json!({"seq": 8, "type": "request", "command": "variables", "arguments": {"variablesReference": 1002}})));
        input.push_str(&frame(&json!({"seq": 9, "type": "request", "command": "stepBack", "arguments": {"threadId": 9}})));
        input.push_str(&frame(&json!({"seq": 10, "type": "request", "command": "evaluate", "arguments": {"expression": "tick"}})));
        input.push_str(&frame(&json!({"seq": 11, "type": "request", "command": "evaluate", "arguments": {"expression": "Balance(t) + 100"}})));
        input.push_str(&frame(&json!({"seq": 12, "type": "request", "command": "setBreakpoints", "arguments": {"breakpoints": [{"line": 3}]}})));
        input.push_str(&frame(&json!({"seq": 13, "type": "request", "command": "continue", "arguments": {"threadId": 9}})));
        input.push_str(&frame(&json!({"seq": 14, "type": "request", "command": "reverseContinue", "arguments": {"threadId": 9}})));
        input.push_str(&frame(&json!({"seq": 15, "type": "request", "command": "exceptionInfo", "arguments": {"threadId": 8}})));
        input.push_str(&frame(
            &json!({"seq": 16, "type": "request", "command": "loadedSources", "arguments": {}}),
        ));
        input.push_str(&frame(&json!({"seq": 17, "type": "request", "command": "setBreakpoints", "arguments": {"breakpoints": [{"line": 1, "condition": "???"}]}})));
        input.push_str(&frame(
            &json!({"seq": 18, "type": "request", "command": "disconnect", "arguments": {}}),
        ));

        let mut output = Vec::new();
        let mut server = DapServer::new();
        server
            .run(Cursor::new(input.as_bytes()), &mut output)
            .unwrap();

        let msgs = parse_all_frames(&output);
        let init_resp = msgs
            .iter()
            .find(|m| m["type"] == "response" && m["command"] == "initialize")
            .unwrap();
        assert_eq!(init_resp["body"]["supportsStepBack"], json!(true));

        let threads_resp = msgs
            .iter()
            .find(|m| m["type"] == "response" && m["command"] == "threads")
            .unwrap();
        assert!(!threads_resp["body"]["threads"]
            .as_array()
            .unwrap()
            .is_empty());

        let eval_resp = msgs
            .iter()
            .find(|m| m["type"] == "response" && m["command"] == "evaluate")
            .unwrap();
        assert_eq!(eval_resp["body"]["result"], json!("0"));

        let cont_stopped = msgs
            .iter()
            .rfind(|m| m["type"] == "event" && m["event"] == "stopped")
            .unwrap();
        assert_eq!(cont_stopped["body"]["reason"], json!("step"));

        let exc_resp = msgs
            .iter()
            .find(|m| m["type"] == "response" && m["command"] == "exceptionInfo")
            .unwrap();
        assert_eq!(exc_resp["body"]["exceptionId"], json!("NonNeg"));

        let src_resp = msgs
            .iter()
            .find(|m| m["type"] == "response" && m["command"] == "loadedSources")
            .unwrap();
        assert!(!src_resp["body"]["sources"].as_array().unwrap().is_empty());

        let bad_bp_resp = msgs
            .iter()
            .rfind(|m| m["type"] == "response" && m["command"] == "setBreakpoints")
            .unwrap();
        assert_eq!(
            bad_bp_resp["body"]["breakpoints"][0]["verified"],
            json!(false)
        );
    }

    #[test]
    fn test_dap_malformed_framing_returns_err() {
        let mut bad = Cursor::new(b"X-Invalid: 1\r\n\r\n{}");
        assert!(read_dap_message(&mut bad).is_err());
    }
}
