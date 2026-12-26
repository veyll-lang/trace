use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use trace_core::{verify_trace, NdjsonIngestor, TraceCursor, VerificationReport, VylTrace};

/// Active debugging session over either a `.vyltrace` bundle or a live `.vyl` execution.
pub struct TraceSession {
    source_path: PathBuf,
    cursor: TraceCursor,
    verification: VerificationReport,
    watches: BTreeMap<String, String>,
}

impl TraceSession {
    /// Open a `.vyltrace`, `.vyl`, or `.vyltest` file.
    pub fn open_file(path: &Path) -> Result<Self> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let trace = if ext == "vyltrace" {
            VylTrace::from_file(path)
                .with_context(|| format!("Failed to load .vyltrace bundle '{}'", path.display()))?
        } else {
            run_live_veyl_debug(path)?
        };

        let verification = verify_trace(&trace);
        let cursor = TraceCursor::new(trace)
            .with_context(|| format!("Failed to initialize cursor for '{}'", path.display()))?;

        Ok(Self {
            source_path: path.to_path_buf(),
            cursor,
            verification,
            watches: BTreeMap::new(),
        })
    }

    pub fn source_path(&self) -> &Path {
        &self.source_path
    }

    pub fn trace(&self) -> &VylTrace {
        self.cursor.trace()
    }

    pub fn cursor(&self) -> &TraceCursor {
        &self.cursor
    }

    pub fn cursor_mut(&mut self) -> &mut TraceCursor {
        &mut self.cursor
    }

    pub fn verification(&self) -> &VerificationReport {
        &self.verification
    }

    pub fn add_watch(&mut self, name: impl Into<String>, expr: impl Into<String>) {
        self.watches.insert(name.into(), expr.into());
    }

    pub fn remove_watch(&mut self, name: &str) -> Option<String> {
        self.watches.remove(name)
    }

    pub fn watches(&self) -> &BTreeMap<String, String> {
        &self.watches
    }

    /// Evaluate all registered watch expressions against the current `(timeline_id, t)`.
    pub fn evaluate_watches(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        let snap = self.cursor.current_snapshot();
        for (name, expr) in &self.watches {
            let val = match expr.trim() {
                "tick" | "t" => self.cursor.current_tick().to_string(),
                "timeline" => format!("#{:02}", self.cursor.current_timeline_id()),
                "hash" => snap
                    .map(|s| s.root_hash.clone())
                    .unwrap_or_else(|| "<none>".to_string()),
                key => snap
                    .and_then(|s| s.values.get(key))
                    .map(|v| v.display_string())
                    .unwrap_or_else(|| "<undefined>".to_string()),
            };
            out.insert(name.clone(), val);
        }
        out
    }
}

/// Locate the `veyl` binary from `VEYL_BIN`, `PATH`, or sibling `../veyll/target/{debug,release}/veyl`.
pub fn find_veyl_binary() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("VEYL_BIN") {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            return Some(p);
        }
    }

    let bin_name = if cfg!(windows) { "veyl.exe" } else { "veyl" };
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(bin_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }

    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        format!("../../../veyll/target/release/{bin_name}"),
        format!("../../../veyll/target/debug/{bin_name}"),
        format!("../../veyll/target/release/{bin_name}"),
        format!("../../veyll/target/debug/{bin_name}"),
    ] {
        let candidate = manifest_dir.join(rel);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn run_live_veyl_debug(path: &Path) -> Result<VylTrace> {
    let veyl_bin = find_veyl_binary().ok_or_else(|| {
        anyhow::anyhow!(
            "Could not locate `veyl` binary to execute '{}'. Set VEYL_BIN or add `veyl` to PATH.",
            path.display()
        )
    })?;

    let mut child = Command::new(&veyl_bin)
        .arg("debug")
        .arg("--stream-json")
        .arg(path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Failed to spawn '{}'", veyl_bin.display()))?;

    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow::anyhow!("Missing stdout pipe from `veyl debug`"))?;
    let mut ingestor = NdjsonIngestor::new();
    for line in BufReader::new(stdout).lines() {
        let line = line?;
        ingestor.feed_line(&line)?;
    }

    let output = child.wait_with_output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("`veyl debug --stream-json` failed: {stderr}");
    }

    Ok(ingestor.into_trace(&path.display().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_open_vyltrace_and_watches() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("ledger.vyltrace");
        let mut session = TraceSession::open_file(&fixture).unwrap();
        assert!(session.verification().valid);
        session.add_watch("bal", "Balance");
        session.add_watch("tick", "t");
        let w = session.evaluate_watches();
        assert!(w.contains_key("bal"));
        assert_eq!(w.get("tick").map(String::as_str), Some("0"));
    }

    #[test]
    fn test_open_live_vyl_if_available() {
        if find_veyl_binary().is_none() {
            return;
        }
        let example = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..")
            .join("veyll")
            .join("examples")
            .join("ledger.vyl");
        if !example.exists() {
            return;
        }
        let session = TraceSession::open_file(&example).unwrap();
        assert!(session.verification().valid);
        assert!(!session.trace().timelines.is_empty());
    }
}
