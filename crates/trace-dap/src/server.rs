use crate::protocol::{DapEvent, DapRequest, DapResponse};
use crate::transport::{read_dap_message, write_dap_message};
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::Path;
use trace_core::{execute_query, parse_breakpoint, Breakpoint, TimelineStatus};
use trace_engine::TraceSession;

fn sync_breakpoints(
    session: &mut TraceSession,
    prune_breakpoints: bool,
    tick_breakpoints: &BTreeMap<i64, Option<String>>,
) {
    session.cursor_mut().clear_breakpoints();
    if prune_breakpoints {
        session.cursor_mut().add_breakpoint(Breakpoint::OnPrune);
    }
    for (&tick, cond) in tick_breakpoints {
        if let Some(expr) = cond {
            if let Ok(bp) = parse_breakpoint(expr) {
                session.cursor_mut().add_breakpoint(bp);
                continue;
            }
        }
        session
            .cursor_mut()
            .add_breakpoint(Breakpoint::AtTick(tick));
    }
}

/// Debug Adapter Protocol (DAP) server for Veyll Trace.
pub struct DapServer {
    session: Option<TraceSession>,
    seq: u64,
    prune_breakpoints: bool,
    tick_breakpoints: BTreeMap<i64, Option<String>>,
}

impl Default for DapServer {
    fn default() -> Self {
        Self::new()
    }
}

impl DapServer {
    pub fn new() -> Self {
        Self {
            session: None,
            seq: 1,
            prune_breakpoints: false,
            tick_breakpoints: BTreeMap::new(),
        }
    }

    fn next_seq(&mut self) -> u64 {
        let s = self.seq;
        self.seq += 1;
        s
    }

    fn send_response<W: Write>(&mut self, writer: &mut W, resp: DapResponse) -> Result<()> {
        let json = serde_json::to_string(&resp)?;
        write_dap_message(writer, &json)
    }

    fn send_event<W: Write>(
        &mut self,
        writer: &mut W,
        event: &str,
        body: Option<Value>,
    ) -> Result<()> {
        let seq = self.next_seq();
        let evt = DapEvent::new(seq, event, body);
        let json = serde_json::to_string(&evt)?;
        write_dap_message(writer, &json)
    }

    /// Run the DAP JSON-RPC loop until `disconnect` or EOF.
    pub fn run<R: BufRead, W: Write>(&mut self, mut reader: R, mut writer: W) -> Result<()> {
        while let Some(raw) = read_dap_message(&mut reader)? {
            let req: DapRequest = match serde_json::from_str(&raw) {
                Ok(r) => r,
                Err(e) => {
                    let seq = self.next_seq();
                    let dummy = DapRequest {
                        seq: 0,
                        msg_type: "request".to_string(),
                        command: "parse".to_string(),
                        arguments: Value::Null,
                    };
                    self.send_response(
                        &mut writer,
                        DapResponse::err(seq, &dummy, format!("Malformed DAP request: {e}")),
                    )?;
                    continue;
                }
            };

            let should_exit = self.handle_request(&req, &mut writer)?;
            if should_exit {
                break;
            }
        }
        Ok(())
    }

    fn handle_request<W: Write>(&mut self, req: &DapRequest, writer: &mut W) -> Result<bool> {
        match req.command.as_str() {
            "initialize" => {
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(
                        seq,
                        req,
                        Some(json!({
                            "supportsConfigurationDoneRequest": true,
                            "supportsStepBack": true,
                            "supportsConditionalBreakpoints": true,
                            "supportsEvaluateForHovers": true,
                            "supportsExceptionInfoRequest": true,
                            "exceptionBreakpointFilters": [
                                {
                                    "filter": "prune",
                                    "label": "Constraint Prune (✕)",
                                    "default": false
                                }
                            ]
                        })),
                    ),
                )?;
                self.send_event(writer, "initialized", None)?;
            }
            "launch" => {
                let program = req
                    .arguments
                    .get("program")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if program.is_empty() {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(seq, req, "Missing `arguments.program` path"),
                    )?;
                    return Ok(false);
                }
                match TraceSession::open_file(Path::new(program)) {
                    Ok(mut session) => {
                        sync_breakpoints(
                            &mut session,
                            self.prune_breakpoints,
                            &self.tick_breakpoints,
                        );
                        let tl_id = session.cursor().current_timeline_id();
                        self.session = Some(session);
                        let seq = self.next_seq();
                        self.send_response(writer, DapResponse::ok(seq, req, None))?;
                        self.send_event(
                            writer,
                            "stopped",
                            Some(json!({
                                "reason": "entry",
                                "threadId": tl_id,
                                "allThreadsStopped": true
                            })),
                        )?;
                    }
                    Err(e) => {
                        let seq = self.next_seq();
                        self.send_response(writer, DapResponse::err(seq, req, e.to_string()))?;
                    }
                }
            }
            "configurationDone" => {
                let seq = self.next_seq();
                self.send_response(writer, DapResponse::ok(seq, req, None))?;
            }
            "threads" => {
                let Some(session) = &self.session else {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(seq, req, "No active trace session"),
                    )?;
                    return Ok(false);
                };
                let threads: Vec<Value> = session
                    .cursor()
                    .all_timeline_summaries()
                    .into_iter()
                    .map(|summary| {
                        let marker = summary.status.marker();
                        let label = summary.status.label();
                        json!({
                            "id": summary.id,
                            "name": format!("Timeline #{:02} {} [{}]", summary.id, marker, label)
                        })
                    })
                    .collect();
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(seq, req, Some(json!({ "threads": threads }))),
                )?;
            }
            "stackTrace" => {
                let thread_id = req.arguments.get("threadId").and_then(|v| v.as_u64());
                let Some(session) = &mut self.session else {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(seq, req, "No active trace session"),
                    )?;
                    return Ok(false);
                };
                if let Some(tid) = thread_id {
                    if tid != session.cursor().current_timeline_id()
                        && session.cursor().timeline_ids().contains(&tid)
                    {
                        let _ = session.cursor_mut().switch_timeline(tid);
                    }
                }
                let source_path = session.source_path().display().to_string();
                let tl = session.cursor().active_timeline();
                let cur_idx = session.cursor().current_idx();
                let mut frames = Vec::new();
                for idx in (0..=cur_idx).rev() {
                    if let Some(tk) = tl.ticks.get(idx) {
                        let event_tag = tk
                            .branch_event
                            .as_ref()
                            .map(|ev| format!(" ▲ {} ({})", ev.branch_name, ev.arm_kind))
                            .unwrap_or_default();
                        frames.push(json!({
                            "id": idx + 1,
                            "name": format!("t={:02} (#{:02}){}", tk.tick, tl.id, event_tag),
                            "source": { "name": source_path, "path": source_path },
                            "line": tk.tick + 1,
                            "column": 1
                        }));
                    }
                }
                let total = frames.len();
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(
                        seq,
                        req,
                        Some(json!({ "stackFrames": frames, "totalFrames": total })),
                    ),
                )?;
            }
            "scopes" => {
                let frame_id = req
                    .arguments
                    .get("frameId")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(1);
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(
                        seq,
                        req,
                        Some(json!({
                            "scopes": [
                                { "name": "State Variables", "variablesReference": 1000 + frame_id, "expensive": false },
                                { "name": "Merkle Integrity", "variablesReference": 2000 + frame_id, "expensive": false },
                                { "name": "Constraints & Events", "variablesReference": 3000 + frame_id, "expensive": false }
                            ]
                        })),
                    ),
                )?;
            }
            "variables" => {
                let var_ref = req
                    .arguments
                    .get("variablesReference")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let Some(session) = &self.session else {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(seq, req, "No active trace session"),
                    )?;
                    return Ok(false);
                };
                let vars = self.build_variables(session, var_ref);
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(seq, req, Some(json!({ "variables": vars }))),
                )?;
            }
            "next" | "stepIn" => {
                let Some(session) = &mut self.session else {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(seq, req, "No active trace session"),
                    )?;
                    return Ok(false);
                };
                let _ = session.cursor_mut().step_forward();
                let tl_id = session.cursor().current_timeline_id();
                let seq = self.next_seq();
                self.send_response(writer, DapResponse::ok(seq, req, None))?;
                self.send_event(
                    writer,
                    "stopped",
                    Some(json!({
                        "reason": "step",
                        "threadId": tl_id,
                        "allThreadsStopped": true
                    })),
                )?;
            }
            "stepBack" => {
                let Some(session) = &mut self.session else {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(seq, req, "No active trace session"),
                    )?;
                    return Ok(false);
                };
                let _ = session.cursor_mut().step_back();
                let tl_id = session.cursor().current_timeline_id();
                let seq = self.next_seq();
                self.send_response(writer, DapResponse::ok(seq, req, None))?;
                self.send_event(
                    writer,
                    "stopped",
                    Some(json!({
                        "reason": "step",
                        "threadId": tl_id,
                        "allThreadsStopped": true
                    })),
                )?;
            }
            "continue" => {
                let Some(session) = &mut self.session else {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(seq, req, "No active trace session"),
                    )?;
                    return Ok(false);
                };
                let moves = session.cursor_mut().continue_forward();
                let hit = moves
                    .last()
                    .and_then(|m| m.breakpoint_hit.as_ref())
                    .is_some();
                let tl_id = session.cursor().current_timeline_id();
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(seq, req, Some(json!({ "allThreadsContinued": true }))),
                )?;
                self.send_event(
                    writer,
                    "stopped",
                    Some(json!({
                        "reason": if hit { "breakpoint" } else { "step" },
                        "threadId": tl_id,
                        "allThreadsStopped": true
                    })),
                )?;
            }
            "reverseContinue" => {
                let Some(session) = &mut self.session else {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(seq, req, "No active trace session"),
                    )?;
                    return Ok(false);
                };
                let moves = session.cursor_mut().reverse_continue();
                let hit = moves
                    .last()
                    .and_then(|m| m.breakpoint_hit.as_ref())
                    .is_some();
                let tl_id = session.cursor().current_timeline_id();
                let seq = self.next_seq();
                self.send_response(writer, DapResponse::ok(seq, req, None))?;
                self.send_event(
                    writer,
                    "stopped",
                    Some(json!({
                        "reason": if hit { "breakpoint" } else { "step" },
                        "threadId": tl_id,
                        "allThreadsStopped": true
                    })),
                )?;
            }
            "setBreakpoints" => {
                self.tick_breakpoints.clear();
                let mut verified = Vec::new();
                if let Some(bps) = req.arguments.get("breakpoints").and_then(|v| v.as_array()) {
                    for bp in bps {
                        let line = bp.get("line").and_then(|v| v.as_i64()).unwrap_or(1);
                        let cond = bp
                            .get("condition")
                            .and_then(|v| v.as_str())
                            .map(str::to_string);
                        let tick = (line - 1).max(0);
                        self.tick_breakpoints.insert(tick, cond);
                        verified.push(json!({ "verified": true, "line": line }));
                    }
                }
                if let Some(session) = &mut self.session {
                    sync_breakpoints(session, self.prune_breakpoints, &self.tick_breakpoints);
                }
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(seq, req, Some(json!({ "breakpoints": verified }))),
                )?;
            }
            "setExceptionBreakpoints" => {
                let filters = req
                    .arguments
                    .get("filters")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                self.prune_breakpoints = filters.iter().any(|f| f.as_str() == Some("prune"));
                if let Some(session) = &mut self.session {
                    sync_breakpoints(session, self.prune_breakpoints, &self.tick_breakpoints);
                }
                let seq = self.next_seq();
                self.send_response(writer, DapResponse::ok(seq, req, None))?;
            }
            "evaluate" => {
                let expr = req
                    .arguments
                    .get("expression")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let Some(session) = &self.session else {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(seq, req, "No active trace session"),
                    )?;
                    return Ok(false);
                };
                let result = self.evaluate_expr(session, expr);
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(
                        seq,
                        req,
                        Some(json!({ "result": result, "variablesReference": 0 })),
                    ),
                )?;
            }
            "disconnect" | "terminate" => {
                let seq = self.next_seq();
                self.send_response(writer, DapResponse::ok(seq, req, None))?;
                return Ok(true);
            }
            other => {
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::err(seq, req, format!("Unsupported DAP command '{other}'")),
                )?;
            }
        }
        Ok(false)
    }

    fn build_variables(&self, session: &TraceSession, var_ref: u64) -> Vec<Value> {
        let mut vars = Vec::new();
        let tl = session.cursor().active_timeline();
        if (1000..2000).contains(&var_ref) {
            let idx = (var_ref - 1001) as usize;
            if let Some(tk) = tl.ticks.get(idx) {
                for (k, v) in &tk.values {
                    vars.push(json!({
                        "name": k,
                        "value": v.display_string(),
                        "variablesReference": 0
                    }));
                }
            }
        } else if (2000..3000).contains(&var_ref) {
            let idx = (var_ref - 2001) as usize;
            if let Some(tk) = tl.ticks.get(idx) {
                let v = session.verification();
                vars.push(json!({
                    "name": "root_hash",
                    "value": tk.root_hash,
                    "variablesReference": 0
                }));
                vars.push(json!({
                    "name": "merkle_verified",
                    "value": if v.valid { "● VERIFIED" } else { "✕ TAMPERED" },
                    "variablesReference": 0
                }));
                vars.push(json!({
                    "name": "schema_version",
                    "value": v.schema_version,
                    "variablesReference": 0
                }));
            }
        } else if (3000..4000).contains(&var_ref) {
            let status = session.cursor().timeline_status(tl.id);
            vars.push(json!({
                "name": "timeline_status",
                "value": format!("{} {}", status.marker(), status.label()),
                "variablesReference": 0
            }));
            for p in &session.trace().pruned {
                vars.push(json!({
                    "name": format!("pruned_#{:02}", p.timeline_id),
                    "value": format!("✕ {} @ t={} ({})", p.constraint_name, p.violation_tick, p.violation_value),
                    "variablesReference": 0
                }));
            }
            if matches!(status, TimelineStatus::Active) && session.trace().pruned.is_empty() {
                vars.push(json!({
                    "name": "constraints",
                    "value": "● All satisfied",
                    "variablesReference": 0
                }));
            }
        }
        vars
    }

    fn evaluate_expr(&self, session: &TraceSession, expr: &str) -> String {
        let cur = session.cursor();
        match expr {
            "tick" | "t" => cur.current_tick().to_string(),
            "timeline" => format!("#{:02}", cur.current_timeline_id()),
            "hash" => cur
                .current_snapshot()
                .map(|s| s.root_hash.clone())
                .unwrap_or_default(),
            _ => {
                if let Some(val) = cur.current_snapshot().and_then(|s| s.values.get(expr)) {
                    return val.display_string();
                }
                if let Ok(q) = execute_query(session.trace(), expr) {
                    return format!("{} hit(s)", q.count);
                }
                "<undefined>".to_string()
            }
        }
    }
}
