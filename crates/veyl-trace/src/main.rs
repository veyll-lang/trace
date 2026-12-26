use anyhow::Result;
use clap::{Parser, Subcommand, ValueEnum};
use std::io::{BufReader, BufWriter};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::ExitCode;
use trace_core::{diff_traces, execute_query, export_trace, verify_trace, ExportFormat, VylTrace};
use trace_dap::DapServer;
use trace_engine::TraceSession;

#[derive(Debug, Parser)]
#[command(
    name = "veyl-trace",
    version,
    about = "Veyll Trace — Inspect every timeline. Reverse every tick."
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Inspect timeline summaries, snapshots at `t`, and state diffs `(t - 1 -> t)`.
    Inspect {
        #[arg(long)]
        timeline: Option<u64>,
        #[arg(long)]
        tick: Option<i64>,
        #[arg(long)]
        json: bool,
        file: PathBuf,
    },
    /// Verify schema_version, canonical floats, and BLAKE3 Merkle roots.
    Verify {
        #[arg(long)]
        json: bool,
        file: PathBuf,
    },
    /// Deterministic structural and cryptographic diff between two `.vyltrace` bundles.
    Diff {
        #[arg(long)]
        json: bool,
        left: PathBuf,
        right: PathBuf,
    },
    /// Query timelines, state predicates, pruned branches, or Merkle hashes.
    Query {
        #[arg(long)]
        json: bool,
        expr: String,
        file: PathBuf,
    },
    /// Launch the interactive Ratatui temporal debugger.
    Tui { file: PathBuf },
    /// Launch the offline local web inspector (`127.0.0.1:<port>`).
    Serve {
        #[arg(long, default_value_t = 7410)]
        port: u16,
        file: PathBuf,
    },
    /// Run the Debug Adapter Protocol (DAP) server over stdio or TCP.
    Dap {
        #[arg(long, default_value_t = true)]
        stdio: bool,
        #[arg(long)]
        port: Option<u16>,
    },
    /// Export a trace to DOT, Mermaid, NDJSON, or CSV.
    Export {
        #[arg(long, value_enum)]
        format: CliExportFormat,
        #[arg(short, long)]
        out: Option<PathBuf>,
        file: PathBuf,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliExportFormat {
    Dot,
    Mermaid,
    Ndjson,
    Csv,
}

impl From<CliExportFormat> for ExportFormat {
    fn from(v: CliExportFormat) -> Self {
        match v {
            CliExportFormat::Dot => ExportFormat::Dot,
            CliExportFormat::Mermaid => ExportFormat::Mermaid,
            CliExportFormat::Ndjson => ExportFormat::Ndjson,
            CliExportFormat::Csv => ExportFormat::Csv,
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Inspect {
            timeline,
            tick,
            json,
            file,
        } => {
            let mut session = TraceSession::open_file(&file)?;
            if let Some(tl) = timeline {
                session.cursor_mut().switch_timeline(tl)?;
            }
            if let Some(t) = tick {
                session.cursor_mut().goto_tick(t)?;
            }
            if json {
                let payload = serde_json::json!({
                    "source_file": session.trace().source_file,
                    "verification": session.verification(),
                    "active_timeline": session.cursor().current_timeline_id(),
                    "active_tick": session.cursor().current_tick(),
                    "snapshot": session.cursor().current_snapshot(),
                    "deltas": session.cursor().current_deltas(),
                    "timelines": session.cursor().all_timeline_summaries(),
                    "pruned": session.trace().pruned,
                    "converged": session.trace().converged,
                });
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                let cur = session.cursor();
                let v = session.verification();
                println!(
                    "VEYLL TRACE · {} (schema v{}) · {}",
                    session.trace().source_file,
                    v.schema_version,
                    if v.valid {
                        format!("● VERIFIED ({} ticks)", v.verified_ticks)
                    } else {
                        format!("✕ TAMPERED ({} mismatch(es))", v.mismatches.len())
                    }
                );
                for s in cur.all_timeline_summaries() {
                    println!(
                        "  {} timeline #{:02} [t=0..{:02}]  {}",
                        s.status.marker(),
                        s.id,
                        s.max_tick,
                        s.status.label()
                    );
                }
                if let Some(snap) = cur.current_snapshot() {
                    println!(
                        "\nSnapshot #{:02} @ t={}  root={}",
                        cur.current_timeline_id(),
                        snap.tick,
                        snap.root_hash
                    );
                    for (k, val) in &snap.values {
                        println!("  {k} = {val}");
                    }
                    let deltas = cur.current_deltas();
                    if !deltas.is_empty() {
                        println!("Deltas (t-1 → t):");
                        for d in deltas {
                            let before = d
                                .before
                                .map(|b| b.display_string())
                                .unwrap_or_else(|| "∅".to_string());
                            let after = d
                                .after
                                .map(|a| a.display_string())
                                .unwrap_or_else(|| "∅".to_string());
                            println!("  {} : {before} → {after}", d.state);
                        }
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Verify { json, file } => {
            let trace = VylTrace::from_file(&file)?;
            let report = verify_trace(&trace);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else if report.valid {
                println!(
                    "● VERIFIED {} ({}/{} ticks, schema v{}, {})",
                    file.display(),
                    report.verified_ticks,
                    report.total_ticks,
                    report.schema_version,
                    report.canonical_float_mode
                );
                if let Some(hint) = &report.legacy_upgrade_hint {
                    println!("  ▲ {hint}");
                }
            } else {
                eprintln!(
                    "✕ INTEGRITY FAILURE in {} ({} mismatch(es)):",
                    file.display(),
                    report.mismatches.len()
                );
                for m in &report.mismatches {
                    eprintln!(
                        "  ✕ timeline #{:02} t={}: {:?} (expected {}, computed {})",
                        m.timeline_id, m.tick, m.kind, m.expected, m.computed
                    );
                }
            }
            if report.valid {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::FAILURE)
            }
        }
        Commands::Diff { json, left, right } => {
            let l_trace = VylTrace::from_file(&left)?;
            let r_trace = VylTrace::from_file(&right)?;
            let report = diff_traces(&l_trace, &r_trace);
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else if report.identical {
                println!(
                    "● IDENTICAL traces ({} == {})",
                    left.display(),
                    right.display()
                );
            } else {
                println!(
                    "✕ DIVERGENCE at timeline #{:02}, t={}",
                    report.first_diverging_timeline.unwrap_or(0),
                    report.first_diverging_tick.unwrap_or(0)
                );
                if let Some(reason) = &report.reason {
                    println!("  reason: {reason}");
                }
                println!("  left : {}", report.left_hash);
                println!("  right: {}", report.right_hash);
                for kd in &report.key_diffs {
                    let b = kd
                        .before
                        .as_ref()
                        .map(|v| v.display_string())
                        .unwrap_or_else(|| "∅".to_string());
                    let a = kd
                        .after
                        .as_ref()
                        .map(|v| v.display_string())
                        .unwrap_or_else(|| "∅".to_string());
                    println!("  {} : {b} → {a}", kd.state);
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Query { json, expr, file } => {
            let trace = VylTrace::from_file(&file)?;
            let res = execute_query(&trace, &expr)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&res)?);
            } else {
                println!("Query `{}`: {} hit(s)", res.query, res.count);
                for h in &res.hits {
                    println!(
                        "  {} #{:02} t={:02}  {}",
                        h.marker, h.timeline_id, h.tick, h.summary
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Tui { file } => {
            trace_tui::run_tui(&file)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Serve { port, file } => {
            trace_web::serve_web(&file, port)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Dap { stdio, port } => {
            if let Some(p) = port {
                let listener = TcpListener::bind(("127.0.0.1", p))?;
                eprintln!("veyl-trace dap listening on 127.0.0.1:{p}");
                let (stream, _) = listener.accept()?;
                let reader = BufReader::new(stream.try_clone()?);
                let writer = BufWriter::new(stream);
                let mut server = DapServer::new();
                server.run(reader, writer)?;
            } else if stdio {
                let stdin = std::io::stdin();
                let stdout = std::io::stdout();
                let reader = BufReader::new(stdin.lock());
                let writer = BufWriter::new(stdout.lock());
                let mut server = DapServer::new();
                server.run(reader, writer)?;
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Export { format, out, file } => {
            let trace = VylTrace::from_file(&file)?;
            let rendered = export_trace(&trace, format.into());
            if let Some(out_path) = out {
                std::fs::write(&out_path, rendered)?;
                println!("Exported to {}", out_path.display());
            } else {
                print!("{rendered}");
            }
            Ok(ExitCode::SUCCESS)
        }
    }
}
