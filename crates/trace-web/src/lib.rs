use anyhow::Result;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;
use tiny_http::{Header, Method, Response, Server, StatusCode};
use trace_core::{
    compute_deltas, create_audit_receipt, diff_timelines, eval_watch_expr, execute_query,
    explain_all_pruned, explain_violation, parse_what_if_spec, prove_tick_key, verify_key_proof,
    verify_trace, DiffOptions, VerificationReport, VylTrace,
};
use trace_engine::TraceSession;

const INDEX_HTML: &str = include_str!("index.html");
const TRACE_ICON_SVG: &str = include_str!("../../../assets/veyll-trace.svg");

#[derive(Serialize)]
struct TraceApiPayload<'a> {
    trace: &'a VylTrace,
    verification: &'a VerificationReport,
}

/// Start the offline local HTTP inspector on `127.0.0.1:<port>`.
pub fn serve_web(path: &Path, port: u16, open_browser: bool) -> Result<()> {
    let session = TraceSession::open_file(path)?;
    let addr = format!("127.0.0.1:{port}");
    let server = Server::http(&addr).map_err(|e| anyhow::anyhow!("Failed to bind {addr}: {e}"))?;
    let url = format!("http://{addr}");
    println!("Veyll Trace web inspector listening at {url}");

    if open_browser {
        open_in_browser(&url);
    }

    for request in server.incoming_requests() {
        let url = request.url().to_string();
        let method = request.method().clone();
        if method != Method::Get {
            let _ = request.respond(
                Response::from_string("Method Not Allowed").with_status_code(StatusCode(405)),
            );
            continue;
        }

        let response = route_request(&session, &url);
        let _ = request.respond(response);
    }

    Ok(())
}

fn open_in_browser(url: &str) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

fn route_request(session: &TraceSession, url: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    if url.len() > 8192 {
        return with_security_headers(
            Response::from_string("URI Too Long").with_status_code(StatusCode(414)),
        );
    }
    if url.contains("..") {
        return with_security_headers(
            Response::from_string("Bad Request").with_status_code(StatusCode(400)),
        );
    }
    if url == "/" || url.starts_with("/?") {
        return html_response(INDEX_HTML);
    }
    if url == "/assets/veyll-trace.svg" {
        return svg_response(TRACE_ICON_SVG);
    }
    if url == "/api/trace" {
        let payload = TraceApiPayload {
            trace: session.trace(),
            verification: session.verification(),
        };
        let json = serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string());
        return json_response(json);
    }
    if url == "/api/verify" {
        let json =
            serde_json::to_string(session.verification()).unwrap_or_else(|_| "{}".to_string());
        return json_response(json);
    }
    if let Some(raw_query) = url.strip_prefix("/api/query?q=") {
        let decoded = url_decode(raw_query);
        match execute_query(session.trace(), &decoded) {
            Ok(res) => {
                let json = serde_json::to_string(&res).unwrap_or_else(|_| "{}".to_string());
                return json_response(json);
            }
            Err(e) => {
                let json = serde_json::json!({ "query": decoded, "count": 0, "hits": [], "error": e.to_string() }).to_string();
                return json_response(json);
            }
        }
    }
    if let Some(qs) = url.strip_prefix("/api/proof?") {
        let mut tl_id: Option<u64> = None;
        let mut tick: Option<i64> = None;
        let mut key: Option<String> = None;
        for part in qs.split('&') {
            if let Some((k, v)) = part.split_once('=') {
                let val = url_decode(v);
                match k {
                    "timeline" => tl_id = val.parse().ok(),
                    "tick" => tick = val.parse().ok(),
                    "key" => key = Some(val),
                    _ => {}
                }
            }
        }
        if let (Some(tl), Some(t), Some(k)) = (tl_id, tick, key) {
            match prove_tick_key(session.trace(), tl, t, &k) {
                Ok(proof) => {
                    let verified =
                        verify_key_proof(session.trace(), tl, t, &k, &proof).unwrap_or(false);
                    let json = serde_json::json!({
                        "timeline_id": tl,
                        "tick": t,
                        "key": k,
                        "verified": verified,
                        "proof": proof,
                    })
                    .to_string();
                    return json_response(json);
                }
                Err(e) => {
                    let json = serde_json::json!({ "error": e.to_string() }).to_string();
                    return json_response(json);
                }
            }
        }
        let json = serde_json::json!({ "error": "expected timeline, tick, and key parameters" })
            .to_string();
        return json_response(json);
    }
    if let Some(qs) = url.strip_prefix("/api/diff?") {
        let mut left_id: Option<u64> = None;
        let mut right_id: Option<u64> = None;
        let mut structural_only = false;
        let mut all_ticks = true;
        for part in qs.split('&') {
            if let Some((k, v)) = part.split_once('=') {
                let val = url_decode(v);
                match k {
                    "left" => left_id = val.parse().ok(),
                    "right" => right_id = val.parse().ok(),
                    "structural" => structural_only = val == "true" || val == "1",
                    "all_ticks" => all_ticks = val != "false" && val != "0",
                    _ => {}
                }
            }
        }
        let ids: Vec<u64> = session.trace().timelines.iter().map(|t| t.id).collect();
        let left = left_id.or_else(|| ids.first().copied());
        let right = right_id.or_else(|| ids.get(1).copied().or(left));
        if let (Some(l), Some(r)) = (left, right) {
            let opts = DiffOptions {
                structural_only,
                all_ticks,
                ..DiffOptions::default()
            };
            match diff_timelines(session.trace(), l, r, opts) {
                Ok(report) => {
                    let json = serde_json::to_string(&report).unwrap_or_else(|_| "{}".to_string());
                    return json_response(json);
                }
                Err(e) => {
                    let json = serde_json::json!({ "error": e.to_string() }).to_string();
                    return json_response(json);
                }
            }
        }
        let json = serde_json::json!({ "error": "no timelines available to diff" }).to_string();
        return json_response(json);
    }
    if url == "/api/heatmap" {
        let heatmap = build_heatmap(session.trace());
        let json = serde_json::to_string(&heatmap).unwrap_or_else(|_| "{}".to_string());
        return json_response(json);
    }
    if url == "/api/audit" {
        match create_audit_receipt(session.source_path()) {
            Ok(receipt) => {
                let json = serde_json::to_string(&receipt).unwrap_or_else(|_| "{}".to_string());
                return json_response(json);
            }
            Err(e) => {
                let json = serde_json::json!({ "error": e.to_string() }).to_string();
                return json_response(json);
            }
        }
    }
    if url == "/api/stats" {
        let trace = session.trace();
        let total_ticks: usize = trace.timelines.iter().map(|t| t.ticks.len()).sum();
        let verification = verify_trace(trace);
        let json = serde_json::json!({
            "timeline_count": trace.timelines.len(),
            "total_ticks": total_ticks,
            "pruned_count": trace.pruned.len(),
            "converged_count": trace.converged.len(),
            "schema_version": trace.schema_version,
            "valid": verification.valid,
        })
        .to_string();
        return json_response(json);
    }
    if url == "/api/explain/all" {
        match explain_all_pruned(session.trace()) {
            Ok(reports) => {
                let json = serde_json::to_string(&reports).unwrap_or_else(|_| "[]".to_string());
                return json_response(json);
            }
            Err(e) => {
                let json = serde_json::json!({ "error": e.to_string() }).to_string();
                return json_response(json);
            }
        }
    }
    if url == "/api/explain" || url.starts_with("/api/explain?") {
        let qs = url.strip_prefix("/api/explain?").unwrap_or("");
        let mut tl_id: Option<u64> = None;
        let mut tick: Option<i64> = None;
        let mut predicate: Option<String> = None;
        let mut what_if_raw: Option<String> = None;
        let mut constraint: Option<String> = None;
        for part in qs.split('&') {
            if let Some((k, v)) = part.split_once('=') {
                let val = url_decode(v);
                if val.is_empty() {
                    continue;
                }
                match k {
                    "timeline" => tl_id = val.parse().ok(),
                    "tick" => tick = val.parse().ok(),
                    "predicate" => predicate = Some(val),
                    "what_if" => what_if_raw = Some(val),
                    "constraint" => constraint = Some(val),
                    _ => {}
                }
            }
        }
        let trace = session.trace();
        let target_tl = tl_id
            .or_else(|| trace.pruned.first().map(|p| p.timeline_id))
            .or_else(|| trace.timelines.first().map(|t| t.id));
        let Some(tl) = target_tl else {
            let json = serde_json::json!({ "error": "no timelines in trace" }).to_string();
            return json_response(json);
        };
        let what_if_pair = match what_if_raw {
            Some(spec) => match parse_what_if_spec(&spec) {
                Ok(mut_spec) => Some((mut_spec, constraint)),
                Err(e) => {
                    let json = serde_json::json!({ "error": e.to_string() }).to_string();
                    return json_response(json);
                }
            },
            None => None,
        };
        match explain_violation(trace, tl, tick, predicate.as_deref(), what_if_pair) {
            Ok(report) => {
                let json = serde_json::to_string(&report).unwrap_or_else(|_| "{}".to_string());
                return json_response(json);
            }
            Err(e) => {
                let json = serde_json::json!({ "error": e.to_string() }).to_string();
                return json_response(json);
            }
        }
    }
    if url == "/api/explain/markdown" || url.starts_with("/api/explain/markdown?") {
        let qs = url.strip_prefix("/api/explain/markdown?").unwrap_or("");
        let mut tl_id: Option<u64> = None;
        let mut tick: Option<i64> = None;
        let mut what_if_raw: Option<String> = None;
        let mut constraint: Option<String> = None;
        for part in qs.split('&') {
            if let Some((k, v)) = part.split_once('=') {
                let val = url_decode(v);
                if val.is_empty() {
                    continue;
                }
                match k {
                    "timeline" => tl_id = val.parse().ok(),
                    "tick" => tick = val.parse().ok(),
                    "what_if" => what_if_raw = Some(val),
                    "constraint" => constraint = Some(val),
                    _ => {}
                }
            }
        }
        let trace = session.trace();
        let target_tl = tl_id
            .or_else(|| trace.pruned.first().map(|p| p.timeline_id))
            .or_else(|| trace.timelines.first().map(|t| t.id));
        let Some(tl) = target_tl else {
            return json_response(
                serde_json::json!({ "error": "no timelines in trace" }).to_string(),
            );
        };
        let what_if_pair = match what_if_raw {
            Some(spec) => match parse_what_if_spec(&spec) {
                Ok(mut_spec) => Some((mut_spec, constraint)),
                Err(e) => {
                    return json_response(
                        serde_json::json!({ "error": e.to_string() }).to_string(),
                    );
                }
            },
            None => None,
        };
        match explain_violation(trace, tl, tick, None, what_if_pair) {
            Ok(report) => {
                let json = serde_json::json!({ "markdown": report.to_markdown() }).to_string();
                return json_response(json);
            }
            Err(e) => {
                return json_response(serde_json::json!({ "error": e.to_string() }).to_string());
            }
        }
    }
    if let Some(qs) = url.strip_prefix("/api/watch?") {
        let mut tl_id: Option<u64> = None;
        let mut tick: Option<i64> = None;
        let mut expr: Option<String> = None;
        for part in qs.split('&') {
            if let Some((k, v)) = part.split_once('=') {
                let val = url_decode(v);
                match k {
                    "timeline" => tl_id = val.parse().ok(),
                    "tick" => tick = val.parse().ok(),
                    "expr" => expr = Some(val),
                    _ => {}
                }
            }
        }
        let trace = session.trace();
        let tl_target = tl_id.or_else(|| trace.timelines.first().map(|t| t.id));
        if let (Some(tl_id_val), Some(expr_str)) = (tl_target, expr) {
            if let Some(tl) = trace.timelines.iter().find(|t| t.id == tl_id_val) {
                let idx = tick
                    .and_then(|t| tl.ticks.iter().position(|tk| tk.tick == t))
                    .unwrap_or(0);
                let actual_tick = tl.ticks.get(idx).map(|tk| tk.tick).unwrap_or(0);
                match eval_watch_expr(tl, idx, &expr_str) {
                    Ok(val) => {
                        let json = serde_json::json!({
                            "timeline_id": tl_id_val,
                            "tick": actual_tick,
                            "expr": expr_str,
                            "value": val.display_string(),
                        })
                        .to_string();
                        return json_response(json);
                    }
                    Err(e) => {
                        return json_response(
                            serde_json::json!({ "error": e.to_string() }).to_string(),
                        );
                    }
                }
            }
        }
        return json_response(
            serde_json::json!({ "error": "expected timeline and expr parameters" }).to_string(),
        );
    }

    with_security_headers(Response::from_string("Not Found").with_status_code(StatusCode(404)))
}

#[derive(Debug, Serialize)]
pub struct HeatmapCell {
    pub tick: i64,
    pub mutations: usize,
    pub changed_keys: Vec<String>,
    pub pruned: bool,
    pub converged: bool,
}

#[derive(Debug, Serialize)]
pub struct HeatmapTimeline {
    pub id: u64,
    pub name: String,
    pub status: String,
    pub cells: Vec<HeatmapCell>,
}

#[derive(Debug, Serialize)]
pub struct TraceHeatmap {
    pub max_mutations: usize,
    pub timelines: Vec<HeatmapTimeline>,
}

/// Compute per-timeline, per-tick state mutation counts for the heatmap view.
pub fn build_heatmap(trace: &VylTrace) -> TraceHeatmap {
    let mut max_mutations = 0usize;
    let mut timelines = Vec::with_capacity(trace.timelines.len());

    for tl in &trace.timelines {
        let mut cells = Vec::with_capacity(tl.ticks.len());
        let mut prev_state: Option<&BTreeMap<String, trace_core::StateValue>> = None;

        let pruned_tick = trace
            .pruned
            .iter()
            .find(|p| p.timeline_id == tl.id)
            .map(|p| p.violation_tick);
        let converged_tick = trace
            .converged
            .iter()
            .find(|c| c.from == tl.id)
            .map(|c| c.at_tick);

        let status = if pruned_tick.is_some() {
            "Pruned"
        } else if converged_tick.is_some() {
            "Converged"
        } else {
            "Active"
        };

        for rec in &tl.ticks {
            let changed_keys: Vec<String> = match prev_state {
                Some(prev) => compute_deltas(prev, &rec.values)
                    .into_iter()
                    .map(|d| d.state)
                    .collect(),
                None => Vec::new(),
            };
            let mutations = changed_keys.len();
            if mutations > max_mutations {
                max_mutations = mutations;
            }
            let pruned = pruned_tick == Some(rec.tick);
            let converged = converged_tick == Some(rec.tick);
            cells.push(HeatmapCell {
                tick: rec.tick,
                mutations,
                changed_keys,
                pruned,
                converged,
            });
            prev_state = Some(&rec.values);
        }

        timelines.push(HeatmapTimeline {
            id: tl.id,
            name: format!("#{:02}", tl.id),
            status: status.to_string(),
            cells,
        });
    }

    TraceHeatmap {
        max_mutations,
        timelines,
    }
}

/// Render a self-contained, zero-CDN offline HTML inspector embedding `trace`,
/// its verification report, and its mutation heatmap.
pub fn render_standalone_html(trace: &VylTrace) -> String {
    let verify = verify_trace(trace);
    let heatmap = build_heatmap(trace);

    let trace_json = serde_json::to_string(trace)
        .unwrap_or_else(|_| "{}".to_string())
        .replace("</", "<\\/");
    let verify_json = serde_json::to_string(&verify)
        .unwrap_or_else(|_| "{}".to_string())
        .replace("</", "<\\/");
    let heatmap_json = serde_json::to_string(&heatmap)
        .unwrap_or_else(|_| "{}".to_string())
        .replace("</", "<\\/");

    let embedded_script = format!(
        "<script>\nwindow.__EMBEDDED_TRACE__ = {trace_json};\nwindow.__EMBEDDED_VERIFY__ = {verify_json};\nwindow.__EMBEDDED_HEATMAP__ = {heatmap_json};\n</script>\n</head>"
    );

    let mut html = INDEX_HTML.replace("</head>", &embedded_script);
    // Inline the brand icon so standalone file:// exports render without an HTTP server.
    let encoded_svg = TRACE_ICON_SVG
        .replace('%', "%25")
        .replace('#', "%23")
        .replace('<', "%3C")
        .replace('>', "%3E")
        .replace('"', "'")
        .replace('\n', " ")
        .replace('\r', "");
    let data_uri = format!("data:image/svg+xml;utf8,{encoded_svg}");
    html = html.replace("/assets/veyll-trace.svg", &data_uri);
    html
}

fn with_security_headers<R: std::io::Read>(mut resp: Response<R>) -> Response<R> {
    let headers = [
        (
            "Content-Security-Policy",
            "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' data:; connect-src 'self'",
        ),
        ("X-Content-Type-Options", "nosniff"),
        ("X-Frame-Options", "DENY"),
        ("Referrer-Policy", "no-referrer"),
    ];
    for (k, v) in headers {
        if let Ok(h) = Header::from_bytes(k, v) {
            resp.add_header(h);
        }
    }
    resp
}

fn html_response(body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let header = Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap();
    with_security_headers(Response::from_string(body).with_header(header))
}

fn svg_response(body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let header = Header::from_bytes("Content-Type", "image/svg+xml").unwrap();
    with_security_headers(Response::from_string(body).with_header(header))
}

fn json_response(body: String) -> Response<std::io::Cursor<Vec<u8>>> {
    let header = Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap();
    with_security_headers(Response::from_string(body).with_header(header))
}

fn url_decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                    if let Ok(b) = u8::from_str_radix(hex_str, 16) {
                        out.push(b);
                        i += 3;
                        continue;
                    }
                }
                out.push(bytes[i]);
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_offline_html_has_zero_cdns() {
        let stripped = INDEX_HTML.replace("http://www.w3.org/2000/svg", "");
        assert!(!stripped.contains("http://"));
        assert!(!stripped.contains("https://"));
        assert!(TRACE_ICON_SVG.contains("<svg"));
    }

    #[test]
    fn test_api_routes_against_fixture() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("ledger.vyltrace");
        let session = TraceSession::open_file(&fixture).unwrap();
        let resp = route_request(&session, "/api/trace");
        assert_eq!(resp.status_code(), StatusCode(200));
        let q_resp = route_request(&session, "/api/query?q=pruned");
        assert_eq!(q_resp.status_code(), StatusCode(200));
        let p_resp = route_request(&session, "/api/proof?timeline=9&tick=0&key=Balance");
        assert_eq!(p_resp.status_code(), StatusCode(200));
        let left_id = session.trace().timelines[0].id;
        let right_id = session.trace().timelines[1].id;
        let d_resp = route_request(
            &session,
            &format!("/api/diff?left={left_id}&right={right_id}"),
        );
        assert_eq!(d_resp.status_code(), StatusCode(200));
        let mut d_body = String::new();
        std::io::Read::read_to_string(&mut d_resp.into_reader(), &mut d_body).unwrap();
        let d_json: serde_json::Value = serde_json::from_str(&d_body).unwrap();
        assert!(d_json.get("identical").is_some());
        assert!(d_json.get("first_diverging_timeline").is_some());
        assert!(d_json.get("first_diverging_tick").is_some());
        assert!(d_json.get("diverging_ticks").is_some());
        let h_resp = route_request(&session, "/api/heatmap");
        assert_eq!(h_resp.status_code(), StatusCode(200));
        let s_resp = route_request(&session, "/api/stats");
        assert_eq!(s_resp.status_code(), StatusCode(200));
        let mut s_body = String::new();
        std::io::Read::read_to_string(&mut s_resp.into_reader(), &mut s_body).unwrap();
        let s_json: serde_json::Value = serde_json::from_str(&s_body).unwrap();
        assert_eq!(s_json["valid"], serde_json::json!(true));
        assert!(s_json["total_ticks"].as_u64().unwrap() > 0);

        let e_resp = route_request(
            &session,
            "/api/explain?timeline=8&what_if=Balance%3D1500%400&constraint=Balance%20%3E%3D%200",
        );
        assert_eq!(e_resp.status_code(), StatusCode(200));
        let mut e_body = String::new();
        std::io::Read::read_to_string(&mut e_resp.into_reader(), &mut e_body).unwrap();
        let e_json: serde_json::Value = serde_json::from_str(&e_body).unwrap();
        assert!(e_json.get("slice").is_some());
        assert!(e_json.get("witness").is_some());
        assert!(e_json.get("summary").is_some());
        assert_eq!(e_json["what_if"]["survives"], serde_json::json!(true));

        let ea_resp = route_request(&session, "/api/explain/all");
        assert_eq!(ea_resp.status_code(), StatusCode(200));

        let a_resp = route_request(&session, "/api/audit");
        assert_eq!(a_resp.status_code(), StatusCode(200));
        let mut a_body = String::new();
        std::io::Read::read_to_string(&mut a_resp.into_reader(), &mut a_body).unwrap();
        let a_json: serde_json::Value = serde_json::from_str(&a_body).unwrap();
        assert!(a_json.get("receipt_hash").is_some());
        assert_eq!(a_json["valid"], serde_json::json!(true));

        let w_resp = route_request(
            &session,
            &format!("/api/watch?timeline={left_id}&tick=1&expr=Balance"),
        );
        assert_eq!(w_resp.status_code(), StatusCode(200));

        let em_resp = route_request(&session, "/api/explain/markdown?timeline=8");
        assert_eq!(em_resp.status_code(), StatusCode(200));
    }

    #[test]
    fn test_render_standalone_html_offline_and_deterministic() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("ledger.vyltrace");
        let session = TraceSession::open_file(&fixture).unwrap();
        let html_a = render_standalone_html(session.trace());
        let html_b = render_standalone_html(session.trace());
        assert_eq!(html_a, html_b);
        assert!(html_a.contains("window.__EMBEDDED_TRACE__"));
        assert!(html_a.contains("window.__EMBEDDED_VERIFY__"));
        assert!(html_a.contains("window.__EMBEDDED_HEATMAP__"));
        assert!(!html_a.contains("/assets/veyll-trace.svg"));
        let stripped = html_a.replace("http://www.w3.org/2000/svg", "");
        assert!(!stripped.contains("http://"));
        assert!(!stripped.contains("https://"));
    }

    #[test]
    fn test_web_security_headers_and_input_guards() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("ledger.vyltrace");
        let session = TraceSession::open_file(&fixture).unwrap();

        let ok = route_request(&session, "/");
        assert_eq!(ok.status_code(), StatusCode(200));
        let header_names: Vec<String> = ok
            .headers()
            .iter()
            .map(|h| h.field.as_str().to_string())
            .collect();
        assert!(header_names
            .iter()
            .any(|n| n.eq_ignore_ascii_case("Content-Security-Policy")));
        assert!(header_names
            .iter()
            .any(|n| n.eq_ignore_ascii_case("X-Content-Type-Options")));
        assert!(header_names
            .iter()
            .any(|n| n.eq_ignore_ascii_case("X-Frame-Options")));

        let trav = route_request(&session, "/api/../etc/passwd");
        assert_eq!(trav.status_code(), StatusCode(400));

        let long_url = format!("/api/query?q={}", "a".repeat(9000));
        let too_long = route_request(&session, &long_url);
        assert_eq!(too_long.status_code(), StatusCode(414));
    }
}
