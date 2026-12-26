use anyhow::{bail, Context, Result};
use clap::{CommandFactory, Parser, Subcommand, ValueEnum};
use std::collections::BTreeSet;
use std::io::{BufReader, BufWriter};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::ExitCode;
use trace_core::{
    create_audit_receipt, create_proof_attestation, diff_timelines, diff_traces_with_options,
    execute_query, explain_violation, export_trace, format_unified_diff, parse_what_if_spec,
    query_to_junit, query_to_sarif, verification_to_junit, verification_to_sarif,
    verify_audit_receipt, verify_proof_attestation, verify_proof_directory, verify_trace,
    verify_trace_strict, violation_to_sarif, AuditReceipt, DiffOptions, ExportFormat,
    IndexedTraceReader, ProofAttestation, ReportFormat, StateValue, TraceIndex, VylTrace,
};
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

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliReportFormat {
    Text,
    Json,
    Sarif,
    Junit,
}

impl From<CliReportFormat> for ReportFormat {
    fn from(v: CliReportFormat) -> Self {
        match v {
            CliReportFormat::Text => ReportFormat::Text,
            CliReportFormat::Json => ReportFormat::Json,
            CliReportFormat::Sarif => ReportFormat::Sarif,
            CliReportFormat::Junit => ReportFormat::Junit,
        }
    }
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
        /// Use `.vyltrace.idx` checkpoint index for O(log T) lazy tick lookup.
        #[arg(long)]
        indexed: bool,
        /// With `--indexed`, verify the `.vyltrace` file's full BLAKE3 digest against the index header.
        #[arg(long)]
        verify_hash: bool,
        /// Bound per-timeline tick retention for large/live traces.
        #[arg(long)]
        max_ticks: Option<usize>,
        file: PathBuf,
    },
    /// Verify schema_version, canonical floats, and BLAKE3 Merkle roots.
    Verify {
        #[arg(long)]
        json: bool,
        /// Reject legacy `0.3` / `0.3.0` schema versions.
        #[arg(long)]
        strict: bool,
        #[arg(long, value_enum, default_value_t = CliReportFormat::Text)]
        format: CliReportFormat,
        file: PathBuf,
    },
    /// Deterministic structural and cryptographic diff between two `.vyltrace` bundles or two timelines.
    Diff {
        #[arg(long)]
        json: bool,
        /// Compare two timelines within `left` (e.g. `--timelines 9,12`).
        #[arg(long)]
        timelines: Option<String>,
        /// Ignore `root_hash` strings and compare state values only.
        #[arg(long)]
        structural: bool,
        /// Ignore `pruned` and `converged` metadata differences.
        #[arg(long)]
        ignore_metadata: bool,
        /// Report all diverging ticks instead of stopping at the first.
        #[arg(long)]
        all_ticks: bool,
        /// Format text output as a unified diff.
        #[arg(long)]
        unified: bool,
        /// Comma-separated state keys to ignore during diffing.
        #[arg(long)]
        ignore_keys: Option<String>,
        /// Comma-separated state keys to exclusively compare.
        #[arg(long)]
        only_keys: Option<String>,
        left: PathBuf,
        right: Option<PathBuf>,
    },
    /// Query timelines, state predicates, pruned branches, or Merkle hashes.
    Query {
        #[arg(long)]
        json: bool,
        #[arg(long, value_enum, default_value_t = CliReportFormat::Text)]
        format: CliReportFormat,
        expr: String,
        file: PathBuf,
    },
    /// Launch the interactive Ratatui temporal debugger.
    Tui {
        /// Bound per-timeline tick retention for large/live traces.
        #[arg(long)]
        max_ticks: Option<usize>,
        file: PathBuf,
    },
    /// Launch the offline local web inspector (`127.0.0.1:<port>`).
    Serve {
        #[arg(long, default_value_t = 7410)]
        port: u16,
        /// Open the local inspector URL in the default browser.
        #[arg(long)]
        open: bool,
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
    /// Build a `.vyltrace.idx` binary checkpoint sidecar index for O(log T) seeking.
    Index {
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long)]
        json: bool,
        file: PathBuf,
    },
    /// Compress a `.vyltrace` bundle to `.vyltrace.zst` using Zstandard.
    Compress {
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = 3)]
        level: i32,
        file: PathBuf,
    },
    /// Decompress a `.vyltrace.zst` bundle back to plain `.vyltrace` JSON.
    Decompress {
        #[arg(short, long)]
        out: Option<PathBuf>,
        file: PathBuf,
    },
    /// Explain a pruned/failing tick via backward temporal slicing, divergence, and what-if re-evaluation.
    Explain {
        #[arg(long)]
        timeline: Option<u64>,
        #[arg(long)]
        tick: Option<i64>,
        #[arg(long)]
        predicate: Option<String>,
        /// Counterfactual mutation `<KEY>=<VALUE>@<TICK>` (e.g. `Balance=1500@0`).
        #[arg(long)]
        what_if: Option<String>,
        /// Constraint expression to evaluate for `--what-if` (e.g. `Balance >= 0`).
        #[arg(long)]
        constraint: Option<String>,
        #[arg(long, value_enum, default_value_t = CliExplainFormat::Text)]
        format: CliExplainFormat,
        #[arg(long)]
        json: bool,
        file: PathBuf,
    },
    /// Generate a portable BLAKE3 MerkleProof attestation for `(timeline, tick, key)`.
    Prove {
        #[arg(long)]
        timeline: u64,
        #[arg(long)]
        tick: i64,
        #[arg(long)]
        key: String,
        #[arg(short, long)]
        out: Option<PathBuf>,
        file: PathBuf,
    },
    /// Verify a single `.vylproof`/`.json` attestation or batch-verify all proofs in `--dir`.
    VerifyProof {
        #[arg(long)]
        trace: Option<PathBuf>,
        #[arg(long)]
        dir: Option<PathBuf>,
        #[arg(long)]
        json: bool,
        proof: Option<PathBuf>,
    },
    /// Generate or verify a tamper-evident audit receipt for a `.vyltrace` archive.
    Audit {
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[arg(long)]
        verify: Option<PathBuf>,
        #[arg(long)]
        json: bool,
        file: PathBuf,
    },
    /// Generate shell completion scripts (`bash`, `zsh`, `fish`, `powershell`, `elvish`).
    Completions {
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
    /// Generate a Troff man page (`veyl-trace.1`).
    Manpage {
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliExplainFormat {
    Text,
    Markdown,
    Json,
    Sarif,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliExportFormat {
    Dot,
    Mermaid,
    Ndjson,
    Csv,
    Markdown,
    JsonDiff,
    Html,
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
            indexed,
            verify_hash,
            max_ticks,
            file,
        } => {
            if indexed {
                let idx_path = PathBuf::from(format!("{}.idx", file.display()));
                let mut reader = IndexedTraceReader::open_or_build(&file, Some(&idx_path))?;
                if verify_hash && !reader.verify_source_blake3()? {
                    bail!(
                        "Source BLAKE3 digest mismatch between '{}' and its .idx header",
                        file.display()
                    );
                }
                let tl_id = timeline
                    .or_else(|| reader.timeline_ids().first().copied())
                    .context("No timelines in index")?;
                let t = tick.unwrap_or(0);
                let snap = reader.get_tick(tl_id, t)?;
                if json {
                    let payload = serde_json::json!({
                        "indexed": true,
                        "active_timeline": tl_id,
                        "active_tick": t,
                        "total_indexed_ticks": reader.total_ticks(),
                        "timelines": reader.timeline_ids(),
                        "snapshot": snap,
                    });
                    println!("{}", serde_json::to_string_pretty(&payload)?);
                } else {
                    println!(
                        "VEYLL TRACE (indexed) · {} · {} ticks indexed",
                        file.display(),
                        reader.total_ticks()
                    );
                    println!("Snapshot #{tl_id:02} @ t={t}  root={}", snap.root_hash);
                    for (k, val) in &snap.values {
                        println!("  {k} = {val}");
                    }
                }
                return Ok(ExitCode::SUCCESS);
            }

            let mut session = TraceSession::open_file_with_retention(&file, max_ticks)?;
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
                let summaries = cur.all_timeline_summaries();
                let total_sum = summaries.len();
                for (idx, s) in summaries.iter().enumerate() {
                    let branch_char = if idx + 1 == total_sum {
                        "└─"
                    } else {
                        "├─"
                    };
                    println!(
                        "  {branch_char} {} timeline #{:02} [t=0..{:02}]  {}",
                        s.status.marker(),
                        s.id,
                        s.max_tick,
                        s.status.label()
                    );
                }
                if let Some(snap) = cur.current_snapshot() {
                    let active_tl = cur.active_timeline();
                    println!(
                        "\nSnapshot #{:02} @ t={}  root={}",
                        cur.current_timeline_id(),
                        snap.tick,
                        snap.root_hash
                    );
                    let key_w = snap
                        .values
                        .keys()
                        .map(|k| k.len())
                        .max()
                        .unwrap_or(8)
                        .max(8);
                    for (k, val) in &snap.values {
                        let series: Vec<f64> = active_tl
                            .ticks
                            .iter()
                            .filter_map(|tk| match tk.values.get(k) {
                                Some(StateValue::Int(i)) => Some(*i as f64),
                                Some(StateValue::Float(f)) if f.is_finite() => Some(*f),
                                _ => None,
                            })
                            .collect();
                        let spark = render_sparkline(&series);
                        if spark.is_empty() {
                            println!("  {k:<key_w$} = {val}");
                        } else {
                            println!("  {k:<key_w$} = {val:>10}  {spark}");
                        }
                    }
                    let deltas = cur.current_deltas();
                    if !deltas.is_empty() {
                        println!("Deltas (t-1 → t):");
                        for d in deltas {
                            println!(
                                "  {:<key_w$} : {}",
                                d.state,
                                format_signed_delta(d.before.as_ref(), d.after.as_ref())
                            );
                        }
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Verify {
            json,
            strict,
            format,
            file,
        } => {
            let trace = VylTrace::from_file(&file)?;
            let report = if strict {
                verify_trace_strict(&trace)
            } else {
                verify_trace(&trace)
            };
            let fmt = if json {
                ReportFormat::Json
            } else {
                format.into()
            };
            let file_str = file.display().to_string();
            match fmt {
                ReportFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                }
                ReportFormat::Sarif => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&verification_to_sarif(&file_str, &report))?
                    );
                }
                ReportFormat::Junit => {
                    print!("{}", verification_to_junit(&file_str, &report));
                }
                ReportFormat::Text => {
                    if report.valid {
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
                }
            }
            if report.valid {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::FAILURE)
            }
        }
        Commands::Diff {
            json,
            timelines,
            structural,
            ignore_metadata,
            all_ticks,
            unified,
            ignore_keys,
            only_keys,
            left,
            right,
        } => {
            let parse_keys = |raw: Option<String>| -> BTreeSet<String> {
                raw.unwrap_or_default()
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            };
            let opts = DiffOptions {
                structural_only: structural,
                ignore_metadata,
                all_ticks,
                ignore_keys: parse_keys(ignore_keys),
                only_keys: parse_keys(only_keys),
            };
            let l_trace = VylTrace::from_file(&left)?;
            let report = if let Some(pair) = timelines {
                let (a, b) = pair
                    .split_once(',')
                    .context("Expected `--timelines <ID1>,<ID2>`")?;
                let id1 = a
                    .trim()
                    .strip_prefix('#')
                    .unwrap_or(a.trim())
                    .parse::<u64>()?;
                let id2 = b
                    .trim()
                    .strip_prefix('#')
                    .unwrap_or(b.trim())
                    .parse::<u64>()?;
                diff_timelines(&l_trace, id1, id2, opts)?
            } else {
                let r_path = right.ok_or_else(|| {
                    anyhow::anyhow!("Expected `<right.vyltrace>` or `--timelines <ID1>,<ID2>`")
                })?;
                let r_trace = VylTrace::from_file(&r_path)?;
                diff_traces_with_options(&l_trace, &r_trace, opts)
            };

            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else if unified {
                print!("{}", format_unified_diff(&report));
            } else if report.identical {
                println!("{} ({})", report.summary_line(), left.display());
            } else {
                println!("{}", report.summary_line());
                if let Some(reason) = &report.reason {
                    println!("  reason: {reason}");
                }
                println!("  left : {}", report.left_hash);
                println!("  right: {}", report.right_hash);
                for dt in &report.diverging_ticks {
                    println!("  tick t={} (#{:02}):", dt.tick, dt.timeline_id);
                    for kd in &dt.key_diffs {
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
                        println!("    {} : {b} → {a}", kd.state);
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Query {
            json,
            format,
            expr,
            file,
        } => {
            let trace = VylTrace::from_file(&file)?;
            let res = execute_query(&trace, &expr)?;
            let fmt = if json {
                ReportFormat::Json
            } else {
                format.into()
            };
            let file_str = file.display().to_string();
            match fmt {
                ReportFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&res)?);
                }
                ReportFormat::Sarif => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&query_to_sarif(&file_str, &res))?
                    );
                }
                ReportFormat::Junit => {
                    print!("{}", query_to_junit(&file_str, &res));
                }
                ReportFormat::Text => {
                    println!("Query `{}`: {} hit(s)", res.query, res.count);
                    if !res.hits.is_empty() {
                        println!("  {:<2} {:<8} {:<5} {}", "St", "Timeline", "Tick", "State");
                        println!("  {:<2} {:<8} {:<5} {}", "--", "--------", "----", "-----");
                        for h in &res.hits {
                            println!(
                                "  {:<2} #{:<7} t={:<3} {}",
                                h.marker,
                                format!("{:02}", h.timeline_id),
                                format!("{:02}", h.tick),
                                h.summary
                            );
                        }
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Tui { max_ticks, file } => {
            trace_tui::run_tui_with_retention(&file, max_ticks)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Serve { port, open, file } => {
            trace_web::serve_web(&file, port, open)?;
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
            } else {
                bail!("Specify --stdio or --port <PORT>");
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Export { format, out, file } => {
            let trace = VylTrace::from_file(&file)?;
            let rendered = match format {
                CliExportFormat::Html => trace_web::render_standalone_html(&trace),
                CliExportFormat::Dot => export_trace(&trace, ExportFormat::Dot),
                CliExportFormat::Mermaid => export_trace(&trace, ExportFormat::Mermaid),
                CliExportFormat::Ndjson => export_trace(&trace, ExportFormat::Ndjson),
                CliExportFormat::Csv => export_trace(&trace, ExportFormat::Csv),
                CliExportFormat::Markdown => export_trace(&trace, ExportFormat::Markdown),
                CliExportFormat::JsonDiff => export_trace(&trace, ExportFormat::JsonDiff),
            };
            if let Some(out_path) = out {
                std::fs::write(&out_path, rendered)?;
                println!("Exported to {}", out_path.display());
            } else {
                print!("{rendered}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Index { out, json, file } => {
            let idx_path = out.unwrap_or_else(|| PathBuf::from(format!("{}.idx", file.display())));
            let index = TraceIndex::build_from_file(&file)?;
            index.write_to_file(&idx_path)?;
            if json {
                let payload = serde_json::json!({
                    "index_file": idx_path.display().to_string(),
                    "version": index.header.version,
                    "timelines": index.header.timeline_count,
                    "ticks": index.header.tick_count,
                    "source_size": index.header.source_size,
                });
                println!("{}", serde_json::to_string_pretty(&payload)?);
            } else {
                println!(
                    "● Indexed {} ({} timelines, {} ticks) -> {}",
                    file.display(),
                    index.header.timeline_count,
                    index.header.tick_count,
                    idx_path.display()
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Compress { out, level, file } => {
            let out_path = out.unwrap_or_else(|| PathBuf::from(format!("{}.zst", file.display())));
            let trace = VylTrace::from_file(&file)?;
            trace.save_file(&out_path, level)?;
            println!(
                "● Compressed {} -> {} (level {})",
                file.display(),
                out_path.display(),
                level
            );
            Ok(ExitCode::SUCCESS)
        }
        Commands::Decompress { out, file } => {
            let out_path = out.unwrap_or_else(|| {
                let s = file.display().to_string();
                PathBuf::from(s.strip_suffix(".zst").unwrap_or("decompressed.vyltrace"))
            });
            let trace = VylTrace::from_file(&file)?;
            trace.save_file(&out_path, 0)?;
            println!(
                "● Decompressed {} -> {}",
                file.display(),
                out_path.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        Commands::Explain {
            timeline,
            tick,
            predicate,
            what_if,
            constraint,
            format,
            json,
            file,
        } => {
            let trace = VylTrace::from_file(&file)?;
            let timeline_id = timeline
                .or_else(|| trace.pruned.first().map(|p| p.timeline_id))
                .or_else(|| trace.timelines.first().map(|t| t.id))
                .context("No timelines found in trace")?;
            let what_if_pair = match what_if {
                Some(spec) => Some((parse_what_if_spec(&spec)?, constraint)),
                None => None,
            };
            let report = explain_violation(
                &trace,
                timeline_id,
                tick,
                predicate.as_deref(),
                what_if_pair,
            )?;
            let fmt = if json { CliExplainFormat::Json } else { format };
            match fmt {
                CliExplainFormat::Json => {
                    println!("{}", serde_json::to_string_pretty(&report)?);
                }
                CliExplainFormat::Sarif => {
                    let file_str = file.display().to_string();
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&violation_to_sarif(&file_str, &report))?
                    );
                }
                CliExplainFormat::Markdown => {
                    print!("{}", report.to_markdown());
                }
                CliExplainFormat::Text => {
                    println!(
                        "Timeline #{:02} @ t={}: {}",
                        report.timeline_id, report.tick, report.summary
                    );
                    println!("  {}", report.divergence.summary);
                    if let Some(w) = &report.witness {
                        println!("  witness: {} = {}", w.constraint_name, w.raw_violation);
                    }
                    println!(
                        "  slice ({}/{} ticks):",
                        report.slice.steps.len(),
                        report.slice.total_ticks_examined
                    );
                    for s in &report.slice.steps {
                        let keys = s
                            .changed_keys
                            .iter()
                            .map(|(k, v)| format!("{k}={v}"))
                            .collect::<Vec<_>>()
                            .join(", ");
                        println!("    t={} | {} | {}", s.tick, s.reason, keys);
                    }
                    if let Some(wi) = &report.what_if {
                        println!("  what-if: {}", wi.summary);
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Prove {
            timeline,
            tick,
            key,
            out,
            file,
        } => {
            let bytes = std::fs::read(&file)?;
            let trace = VylTrace::from_file(&file)?;
            let att = create_proof_attestation(&trace, Some(&bytes), timeline, tick, &key)?;
            let rendered = serde_json::to_string_pretty(&att)?;
            if let Some(out_path) = out {
                std::fs::write(&out_path, &rendered)?;
                println!("● Wrote MerkleProof attestation to {}", out_path.display());
            } else {
                println!("{rendered}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::VerifyProof {
            trace,
            dir,
            json,
            proof,
        } => {
            let loaded_trace = match trace {
                Some(p) => Some(VylTrace::from_file(&p)?),
                None => None,
            };
            if let Some(dir_path) = dir {
                let batch = verify_proof_directory(&dir_path, loaded_trace.as_ref())?;
                if json {
                    println!("{}", serde_json::to_string_pretty(&batch)?);
                } else {
                    let file_w = batch
                        .results
                        .iter()
                        .filter_map(|r| r.file.as_ref().map(|s| s.len()))
                        .max()
                        .unwrap_or(10)
                        .max(10);
                    println!(
                        "  {:<file_w$}  {:<8}  {:<8}  {:<5}  {}",
                        "File", "Status", "Timeline", "Tick", "Key"
                    );
                    for r in &batch.results {
                        let fname = r.file.as_deref().unwrap_or("<unknown>");
                        let status = if r.valid { "● VALID" } else { "✕ FAIL" };
                        println!(
                            "  {:<file_w$}  {:<8}  #{:<7}  t={:<3}  {}",
                            fname,
                            status,
                            format!("{:02}", r.timeline_id),
                            r.tick,
                            r.key
                        );
                    }
                    println!("{}", batch.summary_line());
                }
                return Ok(if batch.valid {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                });
            }

            let proof_path = proof.context("Provide `<proof.vylproof>` or `--dir <DIR>`")?;
            let raw = std::fs::read_to_string(&proof_path)?;
            let att: ProofAttestation = serde_json::from_str(&raw)?;
            let res = verify_proof_attestation(&att, loaded_trace.as_ref());
            if json {
                println!("{}", serde_json::to_string_pretty(&res)?);
            } else {
                println!("{}", res.reason);
            }
            Ok(if res.valid {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Commands::Audit {
            out,
            verify,
            json,
            file,
        } => {
            if let Some(receipt_path) = verify {
                let raw = std::fs::read_to_string(&receipt_path)?;
                let receipt: AuditReceipt = serde_json::from_str(&raw)?;
                let ok = verify_audit_receipt(&receipt, Some(&file))?;
                if json {
                    let payload = serde_json::json!({
                        "valid": ok,
                        "receipt_hash": receipt.receipt_hash,
                        "trace_blake3": receipt.trace_blake3,
                    });
                    println!("{}", serde_json::to_string_pretty(&payload)?);
                } else if ok {
                    println!("● AUDIT VERIFIED ({})", receipt.receipt_hash);
                } else {
                    println!("✕ AUDIT MISMATCH ({})", receipt.receipt_hash);
                }
                return Ok(if ok {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                });
            }

            let receipt = create_audit_receipt(&file)?;
            let rendered = serde_json::to_string_pretty(&receipt)?;
            if let Some(out_path) = out {
                std::fs::write(&out_path, &rendered)?;
                if json {
                    println!("{rendered}");
                } else {
                    println!(
                        "● Audit receipt {} -> {}",
                        receipt.receipt_hash,
                        out_path.display()
                    );
                }
            } else {
                println!("{rendered}");
            }
            Ok(if receipt.valid {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        Commands::Completions { shell } => {
            let mut cmd = Cli::command();
            clap_complete::generate(shell, &mut cmd, "veyl-trace", &mut std::io::stdout());
            Ok(ExitCode::SUCCESS)
        }
        Commands::Manpage { out } => {
            let cmd = Cli::command();
            let man = clap_mangen::Man::new(cmd);
            let mut buf = Vec::new();
            man.render(&mut buf)?;
            if let Some(out_path) = out {
                std::fs::write(&out_path, &buf)?;
                println!("● Wrote man page to {}", out_path.display());
            } else {
                print!("{}", String::from_utf8_lossy(&buf));
            }
            Ok(if buf.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::SUCCESS
            })
        }
    }
}

fn render_sparkline(vals: &[f64]) -> String {
    if vals.len() < 2 {
        return String::new();
    }
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let min = vals.iter().copied().fold(f64::INFINITY, f64::min);
    let max = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let span = max - min;
    vals.iter()
        .map(|&v| {
            if span <= f64::EPSILON {
                BARS[3]
            } else {
                let idx = (((v - min) / span) * 7.0).round().clamp(0.0, 7.0) as usize;
                BARS[idx]
            }
        })
        .collect()
}

fn format_signed_delta(before: Option<&StateValue>, after: Option<&StateValue>) -> String {
    let b_str = before
        .map(|b| b.display_string())
        .unwrap_or_else(|| "∅".to_string());
    let a_str = after
        .map(|a| a.display_string())
        .unwrap_or_else(|| "∅".to_string());
    match (before, after) {
        (Some(StateValue::Int(b)), Some(StateValue::Int(a))) => {
            let d = a.saturating_sub(*b);
            let sign = if d > 0 { "+" } else { "" };
            format!("{b_str} → {a_str} ({sign}{d})")
        }
        (Some(StateValue::Float(b)), Some(StateValue::Float(a))) => {
            let d = a - b;
            let sign = if d > 0.0 { "+" } else { "" };
            format!("{b_str} → {a_str} ({sign}{d:.4})")
        }
        _ => format!("{b_str} → {a_str}"),
    }
}
