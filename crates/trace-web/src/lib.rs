use anyhow::Result;
use serde::Serialize;
use std::path::Path;
use tiny_http::{Header, Method, Response, Server, StatusCode};
use trace_core::{execute_query, prove_tick_key, verify_key_proof, VerificationReport, VylTrace};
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

    Response::from_string("Not Found").with_status_code(StatusCode(404))
}

fn html_response(body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let header = Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap();
    Response::from_string(body).with_header(header)
}

fn svg_response(body: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let header = Header::from_bytes("Content-Type", "image/svg+xml").unwrap();
    Response::from_string(body).with_header(header)
}

fn json_response(body: String) -> Response<std::io::Cursor<Vec<u8>>> {
    let header = Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap();
    Response::from_string(body).with_header(header)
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
    }
}
