use crate::protocol::{DapEvent, DapRequest, DapResponse};
use crate::source_map::VylSourceIndex;
use crate::transport::{read_dap_message, write_dap_message};
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Write};
use std::path::Path;
use trace_core::{
    compute_deltas, eval_watch_expr, execute_query, parse_breakpoint, Breakpoint, StateValue,
};
use trace_engine::TraceSession;

/// Tick/line breakpoint configuration including optional condition, hit count, and logpoint message.
#[derive(Debug, Clone, Default)]
pub struct TickBreakpoint {
    pub condition: Option<String>,
    pub hit_condition: Option<usize>,
    pub log_message: Option<String>,
    pub hit_count: usize,
}

fn sync_breakpoints(
    session: &mut TraceSession,
    prune_breakpoints: bool,
    tick_breakpoints: &BTreeMap<i64, TickBreakpoint>,
    data_breakpoints: &BTreeSet<String>,
    function_breakpoints: &BTreeSet<String>,
) {
    session.cursor_mut().clear_breakpoints();
    if prune_breakpoints {
        session.cursor_mut().add_breakpoint(Breakpoint::OnPrune);
    }
    for name in data_breakpoints {
        session
            .cursor_mut()
            .add_breakpoint(Breakpoint::OnStateChange(name.clone()));
    }
    for branch in function_breakpoints {
        session
            .cursor_mut()
            .add_breakpoint(Breakpoint::OnBranch(branch.clone()));
    }
    for (&tick, cfg) in tick_breakpoints {
        if cfg.log_message.is_some() || cfg.hit_condition.is_some() {
            // Handled explicitly in step-by-step continue/reverseContinue loop.
            continue;
        }
        if let Some(expr) = &cfg.condition {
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
    source_index: Option<VylSourceIndex>,
    seq: u64,
    prune_breakpoints: bool,
    tick_breakpoints: BTreeMap<i64, TickBreakpoint>,
    data_breakpoints: BTreeSet<String>,
    function_breakpoints: BTreeSet<String>,
    nested_vars: BTreeMap<u64, StateValue>,
    next_var_ref: u64,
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
            source_index: None,
            seq: 1,
            prune_breakpoints: false,
            tick_breakpoints: BTreeMap::new(),
            data_breakpoints: BTreeSet::new(),
            function_breakpoints: BTreeSet::new(),
            nested_vars: BTreeMap::new(),
            next_var_ref: 10_000,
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

    fn open_session_for_path(
        &mut self,
        program: &str,
        timeline: Option<u64>,
        tick: Option<i64>,
    ) -> Result<u64> {
        let mut session = TraceSession::open_file(Path::new(program))?;
        if let Some(tl) = timeline {
            session.cursor_mut().switch_timeline(tl)?;
        }
        if let Some(t) = tick {
            session.cursor_mut().goto_tick(t)?;
        }
        for cfg in self.tick_breakpoints.values_mut() {
            cfg.hit_count = 0;
        }
        sync_breakpoints(
            &mut session,
            self.prune_breakpoints,
            &self.tick_breakpoints,
            &self.data_breakpoints,
            &self.function_breakpoints,
        );
        let source_path = session.trace().source_file.clone();
        self.source_index = VylSourceIndex::from_file(Path::new(&source_path))
            .or_else(|| VylSourceIndex::from_file(Path::new(program)));
        let tl_id = session.cursor().current_timeline_id();
        self.session = Some(session);
        Ok(tl_id)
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
                            "supportsRestartRequest": true,
                            "supportsDataBreakpoints": true,
                            "supportsFunctionBreakpoints": true,
                            "supportsCompletionsRequest": true,
                            "supportsHitConditionalBreakpoints": true,
                            "supportsLogPoints": true,
                            "supportsConditionalBreakpoints": true,
                            "supportsEvaluateForHovers": true,
                            "supportsExceptionInfoRequest": true,
                            "supportsLoadedSourcesRequest": true,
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
            "launch" | "attach" => {
                let program = req
                    .arguments
                    .get("program")
                    .or_else(|| req.arguments.get("traceFile"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if program.is_empty() {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(
                            seq,
                            req,
                            "Missing `arguments.program` or `traceFile` path",
                        ),
                    )?;
                    return Ok(false);
                }
                let timeline = req.arguments.get("timeline").and_then(|v| v.as_u64());
                let tick = req.arguments.get("tick").and_then(|v| v.as_i64());
                match self.open_session_for_path(program, timeline, tick) {
                    Ok(tl_id) => {
                        let seq = self.next_seq();
                        self.send_response(writer, DapResponse::ok(seq, req, None))?;
                        let reason = if req.command == "attach" {
                            "attach"
                        } else {
                            "entry"
                        };
                        self.send_event(
                            writer,
                            "stopped",
                            Some(json!({
                                "reason": reason,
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
            "restart" => {
                let Some(session) = &self.session else {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(seq, req, "No active trace session to restart"),
                    )?;
                    return Ok(false);
                };
                let program = session.source_path().display().to_string();
                match self.open_session_for_path(&program, None, None) {
                    Ok(tl_id) => {
                        let seq = self.next_seq();
                        self.send_response(writer, DapResponse::ok(seq, req, None))?;
                        self.send_event(
                            writer,
                            "stopped",
                            Some(json!({
                                "reason": "restart",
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
            "pause" => {
                let tl_id = self
                    .session
                    .as_ref()
                    .map(|s| s.cursor().current_timeline_id())
                    .unwrap_or(1);
                let seq = self.next_seq();
                self.send_response(writer, DapResponse::ok(seq, req, None))?;
                self.send_event(
                    writer,
                    "stopped",
                    Some(json!({
                        "reason": "pause",
                        "threadId": tl_id,
                        "allThreadsStopped": true
                    })),
                )?;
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
                let source_path = self
                    .source_index
                    .as_ref()
                    .map(|s| s.source_path.clone())
                    .unwrap_or_else(|| session.source_path().display().to_string());
                let tl = session.cursor().active_timeline();
                let cur_idx = session.cursor().current_idx();
                let mut frames = Vec::new();
                for idx in (0..=cur_idx).rev() {
                    if let Some(tk) = tl.ticks.get(idx) {
                        let changed_keys: Vec<String> = if idx > 0 {
                            compute_deltas(&tl.ticks[idx - 1].values, &tk.values)
                                .into_iter()
                                .map(|d| d.state)
                                .collect()
                        } else {
                            Vec::new()
                        };
                        let (line, column) = self
                            .source_index
                            .as_ref()
                            .and_then(|si| si.resolve_tick_span(tk, &changed_keys))
                            .map(|sp| (sp.line as i64, sp.column as i64))
                            .unwrap_or((tk.tick + 1, 1));
                        let event_tag = tk
                            .branch_event
                            .as_ref()
                            .map(|ev| format!(" ▲ {} ({})", ev.branch_name, ev.arm_kind))
                            .unwrap_or_default();
                        frames.push(json!({
                            "id": idx + 1,
                            "name": format!("t={:02} (#{:02}){}", tk.tick, tl.id, event_tag),
                            "source": { "name": source_path, "path": source_path },
                            "line": line,
                            "column": column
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
                let trace_clone = session.trace().clone();
                let tl_active = session.cursor().active_timeline().clone();
                let verification = session.verification().clone();
                let vars = self.build_variables(&trace_clone, &tl_active, &verification, var_ref);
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
            "stepOut" => {
                let Some(session) = &mut self.session else {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(seq, req, "No active trace session"),
                    )?;
                    return Ok(false);
                };
                let cur_idx = session.cursor().current_idx();
                let ticks = &session.cursor().active_timeline().ticks;
                let target_tick = ticks
                    .iter()
                    .skip(cur_idx + 1)
                    .find(|tk| tk.branch_event.is_some())
                    .or_else(|| ticks.last())
                    .map(|tk| tk.tick);
                if let Some(t) = target_tick {
                    let _ = session.cursor_mut().goto_tick(t);
                }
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
                self.run_until_stop(true, req, writer)?;
            }
            "reverseContinue" => {
                self.run_until_stop(false, req, writer)?;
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
                        if let Some(expr) = &cond {
                            if let Err(e) = parse_breakpoint(expr) {
                                verified.push(json!({
                                    "verified": false,
                                    "line": line,
                                    "message": e.to_string()
                                }));
                                continue;
                            }
                        }
                        let hit_condition = bp
                            .get("hitCondition")
                            .and_then(|v| v.as_str())
                            .and_then(|s| s.trim().parse::<usize>().ok());
                        let log_message = bp
                            .get("logMessage")
                            .and_then(|v| v.as_str())
                            .map(str::to_string);
                        let tick = (line - 1).max(0);
                        self.tick_breakpoints.insert(
                            tick,
                            TickBreakpoint {
                                condition: cond,
                                hit_condition,
                                log_message,
                                hit_count: 0,
                            },
                        );
                        verified.push(json!({ "verified": true, "line": line }));
                    }
                }
                if let Some(session) = &mut self.session {
                    sync_breakpoints(
                        session,
                        self.prune_breakpoints,
                        &self.tick_breakpoints,
                        &self.data_breakpoints,
                        &self.function_breakpoints,
                    );
                }
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(seq, req, Some(json!({ "breakpoints": verified }))),
                )?;
            }
            "dataBreakpointInfo" => {
                let name = req
                    .arguments
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let seq = self.next_seq();
                if name.is_empty() {
                    self.send_response(
                        writer,
                        DapResponse::ok(
                            seq,
                            req,
                            Some(json!({ "dataId": null, "description": "No state variable selected" })),
                        ),
                    )?;
                } else {
                    self.send_response(
                        writer,
                        DapResponse::ok(
                            seq,
                            req,
                            Some(json!({
                                "dataId": format!("state:{name}"),
                                "description": format!("Break on state '{name}' mutation"),
                                "accessTypes": ["write"],
                                "canPersist": true
                            })),
                        ),
                    )?;
                }
            }
            "setDataBreakpoints" => {
                self.data_breakpoints.clear();
                let mut verified = Vec::new();
                if let Some(bps) = req.arguments.get("breakpoints").and_then(|v| v.as_array()) {
                    for bp in bps {
                        let raw_id = bp.get("dataId").and_then(|v| v.as_str()).unwrap_or("");
                        let name = raw_id.strip_prefix("state:").unwrap_or(raw_id).trim();
                        if name.is_empty() {
                            verified.push(json!({ "verified": false, "message": "Empty dataId" }));
                        } else {
                            self.data_breakpoints.insert(name.to_string());
                            verified.push(json!({ "verified": true }));
                        }
                    }
                }
                if let Some(session) = &mut self.session {
                    sync_breakpoints(
                        session,
                        self.prune_breakpoints,
                        &self.tick_breakpoints,
                        &self.data_breakpoints,
                        &self.function_breakpoints,
                    );
                }
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(seq, req, Some(json!({ "breakpoints": verified }))),
                )?;
            }
            "setFunctionBreakpoints" => {
                self.function_breakpoints.clear();
                let mut verified = Vec::new();
                if let Some(bps) = req.arguments.get("breakpoints").and_then(|v| v.as_array()) {
                    for bp in bps {
                        let name = bp.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
                        if name.is_empty() {
                            verified
                                .push(json!({ "verified": false, "message": "Empty branch name" }));
                        } else {
                            self.function_breakpoints.insert(name.to_string());
                            verified.push(json!({ "verified": true }));
                        }
                    }
                }
                if let Some(session) = &mut self.session {
                    sync_breakpoints(
                        session,
                        self.prune_breakpoints,
                        &self.tick_breakpoints,
                        &self.data_breakpoints,
                        &self.function_breakpoints,
                    );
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
                    sync_breakpoints(
                        session,
                        self.prune_breakpoints,
                        &self.tick_breakpoints,
                        &self.data_breakpoints,
                        &self.function_breakpoints,
                    );
                }
                let seq = self.next_seq();
                self.send_response(writer, DapResponse::ok(seq, req, None))?;
            }
            "completions" => {
                let prefix = req
                    .arguments
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                let mut targets = Vec::new();
                if let Some(session) = &self.session {
                    if let Some(snap) = session.cursor().current_snapshot() {
                        for k in snap.values.keys() {
                            if prefix.is_empty() || k.starts_with(prefix) {
                                targets.push(json!({ "label": k, "type": "variable" }));
                            }
                        }
                    }
                }
                for (fn_name, kind) in [
                    ("delta(", "function"),
                    ("abs(", "function"),
                    ("min(", "function"),
                    ("max(", "function"),
                    ("len(", "function"),
                    ("clamp(", "function"),
                    ("round(", "function"),
                    ("where ", "keyword"),
                    ("pruned", "keyword"),
                    ("converged", "keyword"),
                    ("between t=", "keyword"),
                    ("changed(", "keyword"),
                    ("is_empty(", "keyword"),
                ] {
                    if prefix.is_empty() || fn_name.starts_with(prefix) {
                        targets.push(json!({ "label": fn_name, "type": kind }));
                    }
                }
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(seq, req, Some(json!({ "targets": targets }))),
                )?;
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
                let result = if expr.eq_ignore_ascii_case("explain") {
                    let tl_id = session.cursor().current_timeline_id();
                    let tick = session.cursor().current_tick();
                    match trace_core::explain_violation(
                        session.trace(),
                        tl_id,
                        Some(tick),
                        None,
                        None,
                    ) {
                        Ok(rep) => format!("{} | {}", rep.summary, rep.divergence.summary),
                        Err(e) => format!("explain error: {e}"),
                    }
                } else if expr.eq_ignore_ascii_case("audit") {
                    trace_core::verify_trace(session.trace()).summary_line()
                } else {
                    self.evaluate_expr(session, expr)
                };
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
            "exceptionInfo" => {
                let thread_id = req.arguments.get("threadId").and_then(|v| v.as_u64());
                let Some(session) = &self.session else {
                    let seq = self.next_seq();
                    self.send_response(
                        writer,
                        DapResponse::err(seq, req, "No active trace session"),
                    )?;
                    return Ok(false);
                };
                let target_tl = thread_id.unwrap_or_else(|| session.cursor().current_timeline_id());
                let pruned = session
                    .trace()
                    .pruned
                    .iter()
                    .find(|p| p.timeline_id == target_tl);
                let body = if let Some(p) = pruned {
                    json!({
                        "exceptionId": p.constraint_name,
                        "description": format!("✕ Constraint '{}' violated at t={}: {}", p.constraint_name, p.violation_tick, p.violation_value),
                        "breakMode": "always",
                        "details": {
                            "message": p.violation_value,
                            "typeName": "ConstraintViolation"
                        }
                    })
                } else {
                    json!({
                        "exceptionId": "none",
                        "description": "No constraint violation on active timeline",
                        "breakMode": "never"
                    })
                };
                let seq = self.next_seq();
                self.send_response(writer, DapResponse::ok(seq, req, Some(body)))?;
            }
            "loadedSources" => {
                let sources = if let Some(session) = &self.session {
                    let p = session.source_path().display().to_string();
                    vec![json!({ "name": p, "path": p })]
                } else {
                    Vec::new()
                };
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(seq, req, Some(json!({ "sources": sources }))),
                )?;
            }
            "modules" => {
                let modules = if let Some(session) = &self.session {
                    let p = session.source_path().display().to_string();
                    vec![json!({ "id": 1, "name": session.trace().source_file, "path": p })]
                } else {
                    Vec::new()
                };
                let total = modules.len();
                let seq = self.next_seq();
                self.send_response(
                    writer,
                    DapResponse::ok(
                        seq,
                        req,
                        Some(json!({ "modules": modules, "totalModules": total })),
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

    fn run_until_stop<W: Write>(
        &mut self,
        forward: bool,
        req: &DapRequest,
        writer: &mut W,
    ) -> Result<()> {
        if self.session.is_none() {
            let seq = self.next_seq();
            self.send_response(
                writer,
                DapResponse::err(seq, req, "No active trace session"),
            )?;
            return Ok(());
        }

        let seq = self.next_seq();
        let body = if forward {
            Some(json!({ "allThreadsContinued": true }))
        } else {
            None
        };
        self.send_response(writer, DapResponse::ok(seq, req, body))?;

        let mut hit_bp = false;
        let mut log_outputs = Vec::new();
        let tl_id;

        {
            let session = self.session.as_mut().unwrap();
            loop {
                let mv = if forward {
                    session.cursor_mut().step_forward()
                } else {
                    session.cursor_mut().step_back()
                };
                let Some(mv) = mv else {
                    break;
                };
                if mv.breakpoint_hit.is_some() {
                    hit_bp = true;
                    break;
                }
                if let Some(cfg) = self.tick_breakpoints.get_mut(&mv.to_tick) {
                    if let Some(tmpl) = &cfg.log_message {
                        let rendered = interpolate_log_message(
                            tmpl,
                            session.cursor().active_timeline(),
                            session.cursor().current_idx(),
                        );
                        log_outputs.push(rendered);
                        continue;
                    }
                    if let Some(req_hits) = cfg.hit_condition {
                        cfg.hit_count += 1;
                        if cfg.hit_count >= req_hits {
                            hit_bp = true;
                            break;
                        }
                    }
                }
            }
            tl_id = session.cursor().current_timeline_id();
        }

        for msg in log_outputs {
            self.send_event(
                writer,
                "output",
                Some(json!({
                    "category": "console",
                    "output": format!("{msg}\n")
                })),
            )?;
        }

        self.send_event(
            writer,
            "stopped",
            Some(json!({
                "reason": if hit_bp { "breakpoint" } else { "step" },
                "threadId": tl_id,
                "allThreadsStopped": true
            })),
        )?;
        Ok(())
    }

    fn register_var(&mut self, val: &StateValue) -> u64 {
        let is_composite = matches!(
            val,
            StateValue::List(_)
                | StateValue::Tuple(_)
                | StateValue::Map(_)
                | StateValue::Struct { .. }
                | StateValue::Enum { .. }
        );
        if !is_composite {
            return 0;
        }
        let id = self.next_var_ref;
        self.next_var_ref += 1;
        self.nested_vars.insert(id, val.clone());
        id
    }

    fn build_variables(
        &mut self,
        trace: &trace_core::VylTrace,
        tl: &trace_core::TraceTimeline,
        v: &trace_core::VerificationReport,
        var_ref: u64,
    ) -> Vec<Value> {
        let mut vars = Vec::new();
        if var_ref >= 10_000 {
            if let Some(composite) = self.nested_vars.get(&var_ref).cloned() {
                match composite {
                    StateValue::List(items) | StateValue::Tuple(items) => {
                        for (i, item) in items.iter().enumerate() {
                            let child_ref = self.register_var(item);
                            vars.push(json!({
                                "name": format!("[{i}]"),
                                "value": item.display_string(),
                                "variablesReference": child_ref
                            }));
                        }
                    }
                    StateValue::Map(map) | StateValue::Struct { fields: map, .. } => {
                        for (k, val) in &map {
                            let child_ref = self.register_var(val);
                            vars.push(json!({
                                "name": k,
                                "value": val.display_string(),
                                "variablesReference": child_ref
                            }));
                        }
                    }
                    StateValue::Enum {
                        enum_name,
                        variant,
                        payload,
                    } => {
                        vars.push(json!({
                            "name": "variant",
                            "value": format!("{enum_name}::{variant}"),
                            "variablesReference": 0
                        }));
                        for (i, item) in payload.iter().enumerate() {
                            let child_ref = self.register_var(item);
                            vars.push(json!({
                                "name": format!("[{i}]"),
                                "value": item.display_string(),
                                "variablesReference": child_ref
                            }));
                        }
                    }
                    _ => {}
                }
            }
            return vars;
        }
        if (1000..2000).contains(&var_ref) {
            let idx = (var_ref - 1001) as usize;
            if let Some(tk) = tl.ticks.get(idx) {
                for (k, val) in &tk.values {
                    let child_ref = self.register_var(val);
                    vars.push(json!({
                        "name": k,
                        "value": val.display_string(),
                        "variablesReference": child_ref
                    }));
                }
            }
        } else if (2000..3000).contains(&var_ref) {
            let idx = (var_ref - 2001) as usize;
            if let Some(tk) = tl.ticks.get(idx) {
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
            let pruned_entry = trace.pruned.iter().find(|p| p.timeline_id == tl.id);
            let converged_entry = trace.converged.iter().find(|c| c.from == tl.id);
            let status_str = if let Some(p) = pruned_entry {
                format!(
                    "✕ PRUNED ({} @ t={}: {})",
                    p.constraint_name, p.violation_tick, p.violation_value
                )
            } else if let Some(c) = converged_entry {
                format!("▲ CONVERGED -> #{:02} @ t={}", c.into, c.at_tick)
            } else {
                "● VERIFIED".to_string()
            };
            vars.push(json!({
                "name": "timeline_status",
                "value": status_str,
                "variablesReference": 0
            }));
            for p in &trace.pruned {
                vars.push(json!({
                    "name": format!("pruned_#{:02}", p.timeline_id),
                    "value": format!("✕ {} @ t={} ({})", p.constraint_name, p.violation_tick, p.violation_value),
                    "variablesReference": 0
                }));
            }
            if pruned_entry.is_none() && trace.pruned.is_empty() {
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
        if expr == "timeline" {
            return format!("#{:02}", cur.current_timeline_id());
        }
        if let Ok(val) = eval_watch_expr(cur.active_timeline(), cur.current_idx(), expr) {
            return val.display_string();
        }
        if let Ok(q) = execute_query(session.trace(), expr) {
            return format!("{} hit(s)", q.count);
        }
        "<undefined>".to_string()
    }
}

fn interpolate_log_message(
    tmpl: &str,
    timeline: &trace_core::TraceTimeline,
    cursor_idx: usize,
) -> String {
    let mut out = String::new();
    let mut rest = tmpl;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find('}') {
            let expr = after_open[..close].trim();
            match eval_watch_expr(timeline, cursor_idx, expr) {
                Ok(v) => out.push_str(&v.display_string()),
                Err(_) => {
                    out.push('{');
                    out.push_str(expr);
                    out.push('}');
                }
            }
            rest = &after_open[close + 1..];
        } else {
            out.push('{');
            rest = after_open;
            break;
        }
    }
    out.push_str(rest);
    out
}
