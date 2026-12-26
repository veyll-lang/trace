use crate::app::{CenterView, PromptMode, TuiApp};
use crate::theme::ThemePalette;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, List, ListItem, Paragraph, Row, Table};
use ratatui::Frame;
use std::collections::{BTreeMap, BTreeSet};
use trace_core::TimelineStatus;

pub fn render(frame: &mut Frame, app: &TuiApp) {
    let pal = app.theme_mode.palette();
    let area = frame.area();
    frame.render_widget(
        Block::default().style(Style::default().bg(pal.bg_primary)),
        area,
    );

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(10),
            Constraint::Length(5),
        ])
        .split(area);

    render_header(frame, root[0], app, &pal);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(32), Constraint::Percentage(68)])
        .split(root[1]);

    render_timelines(frame, body[0], app, &pal);
    match app.center_view {
        CenterView::StateTree => render_state_tree(frame, body[1], app, &pal),
        CenterView::DiffPane => render_diff_pane(frame, body[1], app, &pal),
        CenterView::ConstraintMatrix => render_constraint_matrix(frame, body[1], app, &pal),
    }
    render_footer(frame, root[2], app, &pal);

    if app.show_help {
        render_help_overlay(frame, area, &pal);
    }
}

fn center_title(active: CenterView) -> String {
    let s = |v: CenterView, label: &str| {
        if v == active {
            format!("[*{label}*]")
        } else {
            format!("[{label}]")
        }
    };
    format!(
        " {} {} {} (Tab) ",
        s(CenterView::StateTree, "1:State"),
        s(CenterView::DiffPane, "2:Diff"),
        s(CenterView::ConstraintMatrix, "3:Matrix")
    )
}

fn render_header(frame: &mut Frame, area: Rect, app: &TuiApp, pal: &ThemePalette) {
    let v = app.session.verification();
    let cur = app.session.cursor();
    let badge = if v.valid {
        Span::styled(
            " ● VERIFIED ",
            Style::default()
                .fg(pal.success)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            " ✕ TAMPERED ",
            Style::default().fg(pal.error).add_modifier(Modifier::BOLD),
        )
    };

    let line = Line::from(vec![
        Span::styled(
            " VEYLL TRACE ",
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled("│ ", Style::default().fg(pal.border_hairline)),
        Span::styled(
            app.session.trace().source_file.clone(),
            Style::default().fg(pal.text_primary),
        ),
        Span::styled(
            format!("  (v{}) ", v.schema_version),
            Style::default().fg(pal.text_secondary),
        ),
        badge,
        Span::styled("│ ", Style::default().fg(pal.border_hairline)),
        Span::styled(
            format!(
                "Timeline #{:02} · t={:02}/{:02} ({:.0}%) ",
                cur.current_timeline_id(),
                cur.current_tick(),
                cur.active_timeline().max_tick,
                cur.progress_pct()
            ),
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("[{}]", app.theme_mode.label()),
            Style::default().fg(pal.text_secondary),
        ),
    ]);

    let header = Paragraph::new(line).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(pal.border_hairline))
            .style(Style::default().bg(pal.bg_secondary)),
    );
    frame.render_widget(header, area);
}

fn render_timelines(frame: &mut Frame, area: Rect, app: &TuiApp, pal: &ThemePalette) {
    let cur_id = app.session.cursor().current_timeline_id();
    let summaries = app.session.cursor().all_timeline_summaries();
    let items: Vec<ListItem> = summaries
        .iter()
        .enumerate()
        .map(|(idx, s)| {
            let (color, marker) = match &s.status {
                TimelineStatus::Active => (pal.success, "●"),
                TimelineStatus::Converged { .. } => (pal.cyan, "▲"),
                TimelineStatus::Pruned { .. } => (pal.error, "✕"),
            };
            let is_active = s.id == cur_id || idx == app.selected_timeline;
            let cmp_tag = if app.compare_timeline_id == Some(s.id) {
                " [cmp]"
            } else {
                ""
            };
            let row_style = if is_active {
                Style::default().bg(pal.bg_surface)
            } else {
                Style::default().bg(pal.bg_secondary)
            };
            let line = Line::from(vec![
                Span::styled(format!(" {marker} "), Style::default().fg(color)),
                Span::styled(
                    format!("#{:02}{cmp_tag} ", s.id),
                    Style::default()
                        .fg(if is_active {
                            pal.accent
                        } else {
                            pal.text_primary
                        })
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("t=0..{:02}  {}", s.max_tick, s.status.label()),
                    Style::default().fg(pal.text_secondary),
                ),
            ]);
            ListItem::new(line).style(row_style)
        })
        .collect();

    let panes = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(6), Constraint::Length(8)])
        .split(area);

    let list = List::new(items).block(
        Block::default()
            .title(Span::styled(
                " Timelines (j/k) ",
                Style::default().fg(pal.accent),
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(pal.border_hairline))
            .style(Style::default().bg(pal.bg_secondary)),
    );
    frame.render_widget(list, panes[0]);

    render_dag_minimap(frame, panes[1], app, pal);
}

fn render_dag_minimap(frame: &mut Frame, area: Rect, app: &TuiApp, pal: &ThemePalette) {
    let trace = app.session.trace();
    let active_tl = app.session.cursor().current_timeline_id();
    let active_t = app.session.cursor().current_tick();

    let mut lines: Vec<Line> = Vec::new();
    for tl in trace.timelines.iter().take(4) {
        let mut spans = vec![Span::styled(
            format!("#{:02} ", tl.id),
            Style::default().fg(if tl.id == active_tl {
                pal.accent
            } else {
                pal.text_secondary
            }),
        )];
        for tk in &tl.ticks {
            let is_cur = tl.id == active_tl && tk.tick == active_t;
            let ch = if is_cur { "◆─" } else { "●─" };
            let color = if is_cur { pal.accent } else { pal.success };
            spans.push(Span::styled(ch, Style::default().fg(color)));
        }
        lines.push(Line::from(spans));
    }
    if let Some(p) = trace.pruned.first() {
        lines.push(Line::from(vec![
            Span::styled(
                format!("✕#{:02} ", p.timeline_id),
                Style::default().fg(pal.error),
            ),
            Span::styled(
                format!("{} @ t={}", p.constraint_name, p.violation_tick),
                Style::default().fg(pal.text_secondary),
            ),
        ]));
    }

    let minimap = Paragraph::new(lines).block(
        Block::default()
            .title(Span::styled(" DAG Minimap ", Style::default().fg(pal.cyan)))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(pal.border_hairline))
            .style(Style::default().bg(pal.bg_secondary)),
    );
    frame.render_widget(minimap, area);
}

fn render_state_tree(frame: &mut Frame, area: Rect, app: &TuiApp, pal: &ThemePalette) {
    let cur = app.session.cursor();
    let deltas = cur.current_deltas();
    let delta_map: BTreeMap<&str, String> = deltas
        .iter()
        .map(|d| {
            let prev = d
                .before
                .as_ref()
                .map(|v| v.display_string())
                .unwrap_or_else(|| "∅".to_string());
            let next = d
                .after
                .as_ref()
                .map(|v| v.display_string())
                .unwrap_or_else(|| "∅".to_string());
            (d.state.as_str(), format!("{prev} → {next}"))
        })
        .collect();

    let mut pruned_bounds: BTreeMap<String, String> = BTreeMap::new();
    for p in &app.session.trace().pruned {
        if let Some((k, v)) = p.violation_value.split_once('=') {
            pruned_bounds
                .entry(k.trim().to_string())
                .or_insert_with(|| format!("{}={}", p.constraint_name, v.trim()));
        }
    }

    let tree_rows = app.current_tree_rows();
    let mut rows = Vec::new();
    for (idx, tr) in tree_rows.iter().enumerate() {
        let indent = "  ".repeat(tr.depth);
        let arrow = if tr.is_composite {
            if tr.is_expanded {
                "▾ "
            } else {
                "▸ "
            }
        } else {
            "  "
        };
        let label = format!("{indent}{arrow}{}", tr.label);
        let mut delta_cell = if tr.depth == 0 {
            delta_map
                .get(tr.label.as_str())
                .cloned()
                .unwrap_or_default()
        } else {
            String::new()
        };
        if tr.depth == 0 {
            if let Some(bound) = pruned_bounds.get(tr.label.as_str()) {
                if delta_cell.is_empty() {
                    delta_cell = format!("[{bound}]");
                } else {
                    delta_cell = format!("{delta_cell}  [{bound}]");
                }
            }
        }
        let row_bg = if idx == app.selected_state_row {
            pal.bg_surface
        } else {
            pal.bg_secondary
        };
        let delta_style = if delta_cell.is_empty() {
            Style::default().fg(pal.text_secondary)
        } else {
            Style::default().fg(pal.accent)
        };
        rows.push(
            Row::new(vec![
                Cell::from(label).style(Style::default().fg(pal.text_primary)),
                Cell::from(tr.value_summary.clone()).style(Style::default().fg(pal.cyan)),
                Cell::from(delta_cell).style(delta_style),
            ])
            .style(Style::default().bg(row_bg)),
        );
    }

    let watches = app.session.evaluate_watches();
    if !watches.is_empty() {
        rows.push(Row::new(vec![
            Cell::from("─ watches ─").style(Style::default().fg(pal.accent)),
            Cell::from(format!("{} active", watches.len()))
                .style(Style::default().fg(pal.text_secondary)),
            Cell::from("").style(Style::default()),
        ]));
        for (name, val) in &watches {
            rows.push(Row::new(vec![
                Cell::from(name.clone()).style(Style::default().fg(pal.accent)),
                Cell::from(val.clone()).style(Style::default().fg(pal.success)),
                Cell::from("watch").style(Style::default().fg(pal.text_secondary)),
            ]));
        }
    }

    if let Some(query) = &app.last_query {
        rows.push(Row::new(vec![
            Cell::from("─ query ─").style(Style::default().fg(pal.accent)),
            Cell::from(format!("{} ({} hits)", query.query, query.count))
                .style(Style::default().fg(pal.text_secondary)),
            Cell::from("n/N jump").style(Style::default().fg(pal.text_secondary)),
        ]));
        for (i, hit) in query.hits.iter().take(4).enumerate() {
            let active_hit = i == app.query_hit_idx;
            rows.push(Row::new(vec![
                Cell::from(format!(
                    "{} #{:02} t={}",
                    hit.marker, hit.timeline_id, hit.tick
                ))
                .style(Style::default().fg(if active_hit {
                    pal.accent
                } else {
                    pal.text_primary
                })),
                Cell::from(hit.summary.clone()).style(Style::default().fg(pal.text_secondary)),
                Cell::from("").style(Style::default()),
            ]));
        }
    }

    let table = Table::new(
        rows,
        [
            Constraint::Percentage(32),
            Constraint::Percentage(36),
            Constraint::Percentage(32),
        ],
    )
    .header(
        Row::new(vec!["Variable / Path", "Value", "Delta (t-1 → t)"])
            .style(Style::default().fg(pal.accent).add_modifier(Modifier::BOLD))
            .bottom_margin(1),
    )
    .block(
        Block::default()
            .title(Span::styled(
                center_title(app.center_view),
                Style::default().fg(pal.accent),
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(pal.border_hairline))
            .style(Style::default().bg(pal.bg_secondary)),
    );
    frame.render_widget(table, area);
}

fn render_diff_pane(frame: &mut Frame, area: Rect, app: &TuiApp, pal: &ThemePalette) {
    let cur = app.session.cursor();
    let left_tl = cur.active_timeline();
    let tick = cur.current_tick();
    let cmp_id = app.compare_timeline_id.unwrap_or(left_tl.id);
    let right_tl = app
        .session
        .trace()
        .timelines
        .iter()
        .find(|t| t.id == cmp_id);

    let left_snap = cur.current_snapshot();
    let right_snap = right_tl.and_then(|t| t.ticks.iter().find(|tk| tk.tick == tick));

    let mut keys = BTreeSet::new();
    if let Some(ls) = left_snap {
        keys.extend(ls.values.keys().cloned());
    }
    if let Some(rs) = right_snap {
        keys.extend(rs.values.keys().cloned());
    }

    let mut rows = Vec::new();
    let hash_match = match (left_snap, right_snap) {
        (Some(ls), Some(rs)) => ls.root_hash == rs.root_hash,
        _ => false,
    };
    rows.push(Row::new(vec![
        Cell::from("merkle_root").style(Style::default().fg(pal.accent)),
        Cell::from(
            left_snap
                .map(|s| s.root_hash.chars().take(14).collect::<String>())
                .unwrap_or_else(|| "∅".to_string()),
        )
        .style(Style::default().fg(pal.text_secondary)),
        Cell::from(
            right_snap
                .map(|s| s.root_hash.chars().take(14).collect::<String>())
                .unwrap_or_else(|| "∅".to_string()),
        )
        .style(Style::default().fg(pal.text_secondary)),
        Cell::from(if hash_match {
            "● MATCH"
        } else {
            "✕ DIVERGED"
        })
        .style(Style::default().fg(if hash_match { pal.success } else { pal.error })),
    ]));

    for k in keys {
        let lv = left_snap.and_then(|s| s.values.get(&k));
        let rv = right_snap.and_then(|s| s.values.get(&k));
        let same = lv == rv;
        rows.push(Row::new(vec![
            Cell::from(k).style(Style::default().fg(pal.text_primary)),
            Cell::from(
                lv.map(|v| v.display_string())
                    .unwrap_or_else(|| "∅".to_string()),
            )
            .style(Style::default().fg(pal.cyan)),
            Cell::from(
                rv.map(|v| v.display_string())
                    .unwrap_or_else(|| "∅".to_string()),
            )
            .style(Style::default().fg(pal.cyan)),
            Cell::from(if same { "● eq" } else { "✕ diff" }).style(Style::default().fg(if same {
                pal.success
            } else {
                pal.error
            })),
        ]));
    }

    let table = Table::new(
        rows,
        [
            Constraint::Percentage(24),
            Constraint::Percentage(28),
            Constraint::Percentage(28),
            Constraint::Percentage(20),
        ],
    )
    .header(
        Row::new(vec![
            "Key".to_string(),
            format!("#{:02} @ t={tick}", left_tl.id),
            format!("#{cmp_id:02} @ t={tick} (D)"),
            "Status".to_string(),
        ])
        .style(Style::default().fg(pal.accent).add_modifier(Modifier::BOLD))
        .bottom_margin(1),
    )
    .block(
        Block::default()
            .title(Span::styled(
                center_title(app.center_view),
                Style::default().fg(pal.accent),
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(pal.border_hairline))
            .style(Style::default().bg(pal.bg_secondary)),
    );
    frame.render_widget(table, area);
}

fn render_constraint_matrix(frame: &mut Frame, area: Rect, app: &TuiApp, pal: &ThemePalette) {
    let trace = app.session.trace();
    let max_t = trace
        .timelines
        .iter()
        .map(|tl| tl.max_tick)
        .chain(trace.pruned.iter().map(|p| p.violation_tick))
        .max()
        .unwrap_or(0)
        .min(10);

    let mut header_cells = vec!["Timeline".to_string()];
    for t in 0..=max_t {
        header_cells.push(format!("t={t}"));
    }

    let mut rows = Vec::new();
    for s in app.session.cursor().all_timeline_summaries() {
        let mut cells = vec![Cell::from(format!("#{:02}", s.id)).style(
            Style::default()
                .fg(pal.text_primary)
                .add_modifier(Modifier::BOLD),
        )];
        for t in 0..=max_t {
            let (sym, col) = match &s.status {
                TimelineStatus::Pruned { violation_tick, .. } if t == *violation_tick => {
                    ("✕", pal.error)
                }
                TimelineStatus::Pruned { violation_tick, .. } if t > *violation_tick => {
                    ("·", pal.text_secondary)
                }
                TimelineStatus::Converged { at_tick, .. } if t == *at_tick => ("▲", pal.cyan),
                _ => ("●", pal.success),
            };
            cells.push(Cell::from(sym).style(Style::default().fg(col)));
        }
        rows.push(Row::new(cells));
    }

    let col_count = (max_t + 2) as usize;
    let mut constraints = vec![Constraint::Length(10)];
    for _ in 1..col_count {
        constraints.push(Constraint::Min(4));
    }

    let table = Table::new(rows, constraints)
        .header(
            Row::new(header_cells)
                .style(Style::default().fg(pal.accent).add_modifier(Modifier::BOLD))
                .bottom_margin(1),
        )
        .block(
            Block::default()
                .title(Span::styled(
                    center_title(app.center_view),
                    Style::default().fg(pal.accent),
                ))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(pal.border_hairline))
                .style(Style::default().bg(pal.bg_secondary)),
        );
    frame.render_widget(table, area);
}

fn render_footer(frame: &mut Frame, area: Rect, app: &TuiApp, pal: &ThemePalette) {
    let cur = app.session.cursor();
    let root_hash = cur
        .current_snapshot()
        .map(|s| s.root_hash.as_str())
        .unwrap_or("<none>");
    let bps = cur.breakpoints().len();

    let prompt_line = match app.prompt_mode {
        PromptMode::Normal => Line::from(vec![
            Span::styled(" [h/l] Step ", Style::default().fg(pal.text_secondary)),
            Span::styled("[Tab] View ", Style::default().fg(pal.text_secondary)),
            Span::styled("[m/'] Mark ", Style::default().fg(pal.text_secondary)),
            Span::styled("[w] Watch ", Style::default().fg(pal.text_secondary)),
            Span::styled("[/] Query ", Style::default().fg(pal.text_secondary)),
            Span::styled("[:] Cmd ", Style::default().fg(pal.text_secondary)),
            Span::styled("[?] Help ", Style::default().fg(pal.text_secondary)),
            Span::styled(&app.status_message, Style::default().fg(pal.accent)),
        ]),
        PromptMode::Breakpoint => Line::from(vec![
            Span::styled(" Breakpoint> ", Style::default().fg(pal.accent)),
            Span::styled(&app.input_buffer, Style::default().fg(pal.text_primary)),
        ]),
        PromptMode::Query => Line::from(vec![
            Span::styled(" Query> ", Style::default().fg(pal.accent)),
            Span::styled(&app.input_buffer, Style::default().fg(pal.text_primary)),
        ]),
        PromptMode::GotoTick => Line::from(vec![
            Span::styled(" Goto Tick> ", Style::default().fg(pal.accent)),
            Span::styled(&app.input_buffer, Style::default().fg(pal.text_primary)),
        ]),
        PromptMode::Watch => Line::from(vec![
            Span::styled(
                " Watch (name=expr or expr)> ",
                Style::default().fg(pal.accent),
            ),
            Span::styled(&app.input_buffer, Style::default().fg(pal.text_primary)),
        ]),
        PromptMode::SetBookmark => Line::from(vec![
            Span::styled(" Bookmark key (a-z)> ", Style::default().fg(pal.accent)),
            Span::styled(&app.input_buffer, Style::default().fg(pal.text_primary)),
        ]),
        PromptMode::JumpBookmark => Line::from(vec![
            Span::styled(" Jump bookmark (a-z)> ", Style::default().fg(pal.accent)),
            Span::styled(&app.input_buffer, Style::default().fg(pal.text_primary)),
        ]),
        PromptMode::CommandPalette => Line::from(vec![
            Span::styled(" :> ", Style::default().fg(pal.accent)),
            Span::styled(&app.input_buffer, Style::default().fg(pal.text_primary)),
        ]),
    };

    let text = vec![
        Line::from(vec![
            Span::styled(" Merkle Root: ", Style::default().fg(pal.text_secondary)),
            Span::styled(root_hash, Style::default().fg(pal.success)),
            Span::styled(
                format!("   Breakpoints: {bps}   Bookmarks: {}", app.bookmarks.len()),
                Style::default().fg(pal.text_secondary),
            ),
        ]),
        prompt_line,
    ];

    let footer = Paragraph::new(text).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(pal.border_hairline))
            .style(Style::default().bg(pal.bg_secondary)),
    );
    frame.render_widget(footer, area);
}

fn render_help_overlay(frame: &mut Frame, area: Rect, pal: &ThemePalette) {
    let width = area.width.min(72);
    let height = area.height.min(19);
    let popup = Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    };
    let lines = vec![
        Line::from(Span::styled(
            " Keybindings ",
            Style::default().fg(pal.accent).add_modifier(Modifier::BOLD),
        )),
        Line::from("  h / l      Step backward / forward (t - 1 / t + 1)"),
        Line::from("  j / k      Switch active timeline"),
        Line::from("  Tab, 1/2/3 Switch view: State Tree / Side-by-Side Diff / Matrix"),
        Line::from("  D          Cycle comparison timeline in Diff view"),
        Line::from("  [ / ]      Select state tree row; Space/Enter expands composite"),
        Line::from("  c / r      Continue forward / Reverse continue"),
        Line::from("  n / N / p  Jump query hits (or next/prev state change)"),
        Line::from("  m / '      Set / jump to tick bookmark (a-z)"),
        Line::from("  y / Y      Copy current snapshot as JSON / Markdown"),
        Line::from("  b / w / /  Breakpoint / Watch / Temporal Query"),
        Line::from("  : / t / ?  Command palette / Toggle Dark-Light / Help"),
        Line::from("  q / Esc    Quit or close overlay"),
    ];
    frame.render_widget(Clear, popup);
    let help = Paragraph::new(lines).block(
        Block::default()
            .title(Span::styled(
                " Veyll Trace Workbench Help (?) ",
                Style::default().fg(pal.accent),
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(pal.accent))
            .style(Style::default().bg(pal.bg_surface).fg(pal.text_primary)),
    );
    frame.render_widget(help, popup);
}
