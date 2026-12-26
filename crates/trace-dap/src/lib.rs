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
        input.push_str(&frame(
            &json!({"seq": 19, "type": "request", "command": "modules", "arguments": {}}),
        ));
        input.push_str(&frame(
            &json!({"seq": 20, "type": "request", "command": "evaluate", "arguments": {"expression": "explain"}}),
        ));
        input.push_str(&frame(
            &json!({"seq": 21, "type": "request", "command": "evaluate", "arguments": {"expression": "audit"}}),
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

        let mod_resp = msgs
            .iter()
            .find(|m| m["type"] == "response" && m["command"] == "modules")
            .unwrap();
        assert_eq!(mod_resp["body"]["totalModules"], json!(1));

        let explain_eval = msgs
            .iter()
            .rfind(|m| m["type"] == "response" && m["command"] == "evaluate")
            .unwrap();
        assert!(explain_eval["body"]["result"]
            .as_str()
            .unwrap()
            .contains("● VERIFIED"));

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

    #[test]
    fn test_dap_v040_attach_restart_data_breakpoints_and_completions() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("ledger.vyltrace");

        let mut input = String::new();
        input.push_str(&frame(
            &json!({"seq": 1, "type": "request", "command": "initialize", "arguments": {}}),
        ));
        input.push_str(&frame(&json!({
            "seq": 2,
            "type": "request",
            "command": "attach",
            "arguments": {"traceFile": fixture.display().to_string(), "timeline": 12, "tick": 2}
        })));
        input.push_str(&frame(&json!({"seq": 3, "type": "request", "command": "dataBreakpointInfo", "arguments": {"name": "Balance"}})));
        input.push_str(&frame(&json!({"seq": 4, "type": "request", "command": "setDataBreakpoints", "arguments": {"breakpoints": [{"dataId": "state:Balance"}]}})));
        input.push_str(&frame(&json!({"seq": 5, "type": "request", "command": "setFunctionBreakpoints", "arguments": {"breakpoints": [{"name": "Transfer"}]}})));
        input.push_str(&frame(&json!({"seq": 6, "type": "request", "command": "completions", "arguments": {"text": "Bal"}})));
        input.push_str(&frame(&json!({"seq": 7, "type": "request", "command": "evaluate", "arguments": {"expression": "delta(Balance)"}})));
        input.push_str(&frame(&json!({"seq": 8, "type": "request", "command": "stepOut", "arguments": {"threadId": 9}})));
        input.push_str(&frame(
            &json!({"seq": 9, "type": "request", "command": "restart", "arguments": {}}),
        ));
        input.push_str(&frame(&json!({"seq": 10, "type": "request", "command": "continue", "arguments": {"threadId": 9}})));
        input.push_str(&frame(
            &json!({"seq": 11, "type": "request", "command": "disconnect", "arguments": {}}),
        ));

        let mut output = Vec::new();
        let mut server = DapServer::new();
        server
            .run(Cursor::new(input.as_bytes()), &mut output)
            .unwrap();

        let msgs = parse_all_frames(&output);
        let init = msgs
            .iter()
            .find(|m| m["type"] == "response" && m["command"] == "initialize")
            .unwrap();
        assert_eq!(init["body"]["supportsRestartRequest"], json!(true));
        assert_eq!(init["body"]["supportsDataBreakpoints"], json!(true));
        assert_eq!(init["body"]["supportsCompletionsRequest"], json!(true));
        assert_eq!(init["body"]["supportsLogPoints"], json!(true));

        let db_info = msgs
            .iter()
            .find(|m| m["type"] == "response" && m["command"] == "dataBreakpointInfo")
            .unwrap();
        assert_eq!(db_info["body"]["dataId"], json!("state:Balance"));

        let comp = msgs
            .iter()
            .find(|m| m["type"] == "response" && m["command"] == "completions")
            .unwrap();
        assert!(comp["body"]["targets"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["label"] == json!("Balance")));

        let eval_delta = msgs
            .iter()
            .find(|m| m["type"] == "response" && m["command"] == "evaluate")
            .unwrap();
        assert_eq!(eval_delta["body"]["result"], json!("400"));

        let restart_stopped = msgs
            .iter()
            .find(|m| {
                m["type"] == "event"
                    && m["event"] == "stopped"
                    && m["body"]["reason"] == json!("restart")
            })
            .unwrap();
        assert_eq!(restart_stopped["body"]["reason"], json!("restart"));
    }

    #[test]
    fn test_dap_v040_logpoints_hit_counts_and_reverse_step_conformance() {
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
        input.push_str(&frame(&json!({
            "seq": 3,
            "type": "request",
            "command": "setBreakpoints",
            "arguments": {
                "breakpoints": [
                    {"line": 2, "logMessage": "bal={Balance}"},
                    {"line": 3, "hitCondition": "1"}
                ]
            }
        })));
        input.push_str(&frame(&json!({"seq": 4, "type": "request", "command": "continue", "arguments": {"threadId": 9}})));
        input.push_str(&frame(&json!({"seq": 5, "type": "request", "command": "evaluate", "arguments": {"expression": "tick"}})));
        input.push_str(&frame(&json!({"seq": 6, "type": "request", "command": "reverseContinue", "arguments": {"threadId": 9}})));
        input.push_str(&frame(&json!({"seq": 7, "type": "request", "command": "evaluate", "arguments": {"expression": "tick"}})));
        input.push_str(&frame(
            &json!({"seq": 8, "type": "request", "command": "disconnect", "arguments": {}}),
        ));

        let mut output = Vec::new();
        let mut server = DapServer::new();
        server
            .run(Cursor::new(input.as_bytes()), &mut output)
            .unwrap();

        let msgs = parse_all_frames(&output);
        let log_evt = msgs
            .iter()
            .find(|m| m["type"] == "event" && m["event"] == "output")
            .unwrap();
        assert!(log_evt["body"]["output"]
            .as_str()
            .unwrap()
            .contains("bal=600"));

        let evals: Vec<&Value> = msgs
            .iter()
            .filter(|m| m["type"] == "response" && m["command"] == "evaluate")
            .collect();
        assert_eq!(evals[0]["body"]["result"], json!("2"));
        assert_eq!(evals[1]["body"]["result"], json!("0"));
    }

    #[test]
    fn test_dap_oversized_payload_and_header_limit_rejected() {
        let huge = format!("Content-Length: {}\r\n\r\n", 64 * 1024 * 1024);
        let mut cur = Cursor::new(huge.as_bytes());
        assert!(read_dap_message(&mut cur).is_err());

        let mut flood = String::new();
        for i in 0..80 {
            flood.push_str(&format!("X-Extra-{i}: 1\r\n"));
        }
        flood.push_str("Content-Length: 2\r\n\r\n{}");
        let mut cur2 = Cursor::new(flood.as_bytes());
        assert!(read_dap_message(&mut cur2).is_err());
    }
}
