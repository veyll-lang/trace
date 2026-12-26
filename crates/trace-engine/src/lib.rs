use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use trace_core::{
    eval_watch_display, verify_trace, NdjsonIngestor, RetentionPolicy, TraceCursor,
    VerificationReport, VylTrace,
};

/// Active debugging session over either a `.vyltrace` bundle or a live `.vyl` execution.
pub struct TraceSession {
    source_path: PathBuf,
    cursor: TraceCursor,
    verification: VerificationReport,
    watches: BTreeMap<String, String>,
    evicted_ticks: usize,
}

impl TraceSession {
    /// Open a `.vyltrace`, `.vyltrace.zst`, `.vyl`, or `.vyltest` file.
    pub fn open_file(path: &Path) -> Result<Self> {
        Self::open_file_with_retention(path, None)
    }

    /// Open a file with an optional per-timeline ring-buffer tick limit (`--max-ticks`).
    pub fn open_file_with_retention(path: &Path, max_ticks: Option<usize>) -> Result<Self> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let (trace, evicted_ticks) = if ext == "vyltrace" || ext == "zst" {
            let mut trace = VylTrace::from_file(path)
                .with_context(|| format!("Failed to load .vyltrace bundle '{}'", path.display()))?;
            let evicted = apply_retention_to_trace(&mut trace, max_ticks);
            (trace, evicted)
        } else {
            run_live_veyl_debug(path, max_ticks)?
        };

        let verification = verify_trace(&trace);
        let cursor = TraceCursor::new(trace)
            .with_context(|| format!("Failed to initialize cursor for '{}'", path.display()))?;

        Ok(Self {
            source_path: path.to_path_buf(),
            cursor,
            verification,
            watches: BTreeMap::new(),
            evicted_ticks,
        })
    }

    pub fn source_path(&self) -> &Path {
        &self.source_path
    }

    pub fn evicted_ticks(&self) -> usize {
        self.evicted_ticks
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

    pub fn clear_watches(&mut self) {
        self.watches.clear();
    }

    /// Evaluate all registered watch expressions against the current `(timeline_id, t)`.
    pub fn evaluate_watches(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        let tl = self.cursor.active_timeline();
        let idx = self.cursor.current_idx();
        for (name, expr) in &self.watches {
            out.insert(name.clone(), eval_watch_display(tl, idx, expr));
        }
        out
    }
}

fn apply_retention_to_trace(trace: &mut VylTrace, max_ticks: Option<usize>) -> usize {
    let Some(max) = max_ticks else {
        return 0;
    };
    let cap = max.max(1);
    let mut evicted = 0usize;
    for tl in &mut trace.timelines {
        if tl.ticks.len() > cap {
            let drop_count = tl.ticks.len() - cap;
            tl.ticks.drain(0..drop_count);
            evicted += drop_count;
        }
    }
    evicted
}

struct LiveStreamState {
    ingestor: NdjsonIngestor,
    events_received: usize,
    finished: bool,
    error: Option<String>,
}

/// Non-blocking incremental reader over a live `veyl debug --stream-json` child process.
pub struct LiveStreamHandle {
    source_path: PathBuf,
    state: Arc<Mutex<LiveStreamState>>,
    child: Option<Child>,
    reader_thread: Option<JoinHandle<()>>,
}

impl LiveStreamHandle {
    pub fn spawn(path: &Path, max_ticks: Option<usize>) -> Result<Self> {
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

        let state = Arc::new(Mutex::new(LiveStreamState {
            ingestor: NdjsonIngestor::with_retention(RetentionPolicy {
                max_ticks_per_timeline: max_ticks,
            }),
            events_received: 0,
            finished: false,
            error: None,
        }));

        let thread_state = Arc::clone(&state);
        let reader_thread = std::thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line_res in reader.lines() {
                match line_res {
                    Ok(line) => {
                        if let Ok(mut guard) = thread_state.lock() {
                            match guard.ingestor.feed_line(&line) {
                                Ok(Some(_)) => guard.events_received += 1,
                                Ok(None) => {}
                                Err(e) => {
                                    guard.error = Some(e.to_string());
                                    break;
                                }
                            }
                        }
                    }
                    Err(e) => {
                        if let Ok(mut guard) = thread_state.lock() {
                            guard.error = Some(e.to_string());
                        }
                        break;
                    }
                }
            }
            if let Ok(mut guard) = thread_state.lock() {
                guard.finished = true;
            }
        });

        Ok(Self {
            source_path: path.to_path_buf(),
            state,
            child: Some(child),
            reader_thread: Some(reader_thread),
        })
    }

    pub fn snapshot_trace(&self) -> VylTrace {
        let guard = self.state.lock().unwrap();
        guard
            .ingestor
            .snapshot_trace(&self.source_path.display().to_string())
    }

    pub fn events_received(&self) -> usize {
        self.state.lock().unwrap().events_received
    }

    pub fn evicted_ticks(&self) -> usize {
        self.state.lock().unwrap().ingestor.evicted_ticks()
    }

    pub fn is_finished(&self) -> bool {
        self.state.lock().unwrap().finished
    }

    pub fn wait(mut self) -> Result<(VylTrace, usize)> {
        if let Some(handle) = self.reader_thread.take() {
            let _ = handle.join();
        }
        if let Some(child) = self.child.take() {
            let output = child.wait_with_output()?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                bail!("`veyl debug --stream-json` failed: {stderr}");
            }
        }
        let guard = self.state.lock().unwrap();
        if let Some(err) = &guard.error {
            bail!("NDJSON stream error: {err}");
        }
        Ok((
            guard
                .ingestor
                .snapshot_trace(&self.source_path.display().to_string()),
            guard.ingestor.evicted_ticks(),
        ))
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(handle) = self.reader_thread.take() {
            let _ = handle.join();
        }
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

fn run_live_veyl_debug(path: &Path, max_ticks: Option<usize>) -> Result<(VylTrace, usize)> {
    let handle = LiveStreamHandle::spawn(path, max_ticks)?;
    handle.wait()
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
    fn test_open_with_retention_and_live_stream_handle() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("ledger.vyltrace");
        let session = TraceSession::open_file_with_retention(&fixture, Some(2)).unwrap();
        assert!(session.evicted_ticks() > 0);
        assert!(session.trace().timelines.iter().all(|t| t.ticks.len() <= 2));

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
        let handle = LiveStreamHandle::spawn(&example, None).unwrap();
        let (trace, _) = handle.wait().unwrap();
        assert!(!trace.timelines.is_empty());
    }
}
