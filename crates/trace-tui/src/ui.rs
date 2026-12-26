use crate::app::{PromptMode, TuiApp};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, List, ListItem, Paragraph, Row, Table};
use ratatui::Frame;
use std::collections::BTreeMap;
use trace_core::TimelineStatus;

const BG_PRIMARY: Color = Color::Rgb(10, 12, 16);
const BG_SECONDARY: Color = Color::Rgb(15, 18, 25);
const BG_SURFACE: Color = Color::Rgb(21, 25, 35);
const BORDER_HAIRLINE: Color = Color::Rgb(35, 42, 59);
const TEXT_PRIMARY: Color = Color::Rgb(241, 243, 247);
const TEXT_SECONDARY: Color = Color::Rgb(155, 163, 181);
const ACCENT_AMBER: Color = Color::Rgb(229, 169, 60);
const STATE_SUCCESS: Color = Color::Rgb(52, 211, 153);
const STATE_CYAN: Color = Color::Rgb(44, 199, 208);
const STATE_ERROR: Color = Color::Rgb(244, 91, 105);

fn use_no_color() -> bool {
    std::env::var_os("NO_COLOR").is_some()
}

fn c(color: Color) -> Color {
    if use_no_color() {
        Color::Reset
    } else {
        color
    }
}

pub fn render(frame: &mut Frame, app: &TuiApp) {
    let area = frame.area();
    frame.render_widget(
        Block::default().style(Style::default().bg(c(BG_PRIMARY))),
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

    render_header(frame, root[0], app);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(34), Constraint::Percentage(66)])
        .split(root[1]);

    render_timelines(frame, body[0], app);
    render_state_table(frame, body[1], app);
    render_footer(frame, root[2], app);

    if app.show_help {
        render_help_overlay(frame, area);
    }
}

fn render_help_overlay(frame: &mut Frame, area: Rect) {
    let width = area.width.min(68);
    let height = area.height.min(16);
    let popup = Rect {
        x: area.x + (area.width.saturating_sub(width)) / 2,
        y: area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    };
    let lines = vec![
        Line::from(Span::styled(
            " Keybindings ",
            Style::default()
                .fg(c(ACCENT_AMBER))
                .add_modifier(Modifier::BOLD),
        )),
        Line::from("  h / ←      Step backward (t → t - 1)"),
        Line::from("  l / →      Step forward  (t → t + 1)"),
        Line::from("  j / k      Switch active timeline"),
        Line::from("  c / r      Continue forward / Reverse continue"),
        Line::from("  n / p      Jump to next / previous state change"),
        Line::from("  g          Jump to tick (goto t)"),
        Line::from("  b          Add conditional/temporal breakpoint"),
        Line::from("  w / W      Add watch expression / Clear watches"),
        Line::from("  /          Run temporal query"),
        Line::from("  ?          Toggle this help overlay"),
        Line::from("  q / Esc    Quit or close prompt"),
    ];
    frame.render_widget(Clear, popup);
    let help = Paragraph::new(lines).block(
        Block::default()
            .title(Span::styled(
                " Veyll Trace Help (?) ",
                Style::default().fg(c(ACCENT_AMBER)),
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(c(ACCENT_AMBER)))
            .style(Style::default().bg(c(BG_SURFACE)).fg(c(TEXT_PRIMARY))),
    );
    frame.render_widget(help, popup);
}

fn render_header(frame: &mut Frame, area: ratatui::layout::Rect, app: &TuiApp) {
    let v = app.session.verification();
    let cur = app.session.cursor();
    let badge = if v.valid {
        Span::styled(
            " ● VERIFIED ",
            Style::default()
                .fg(STATE_SUCCESS)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            " ✕ TAMPERED ",
            Style::default()
                .fg(STATE_ERROR)
                .add_modifier(Modifier::BOLD),
        )
    };

    let line = Line::from(vec![
        Span::styled(
            " VEYLL TRACE ",
            Style::default()
                .fg(ACCENT_AMBER)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled("│ ", Style::default().fg(BORDER_HAIRLINE)),
        Span::styled(
            app.session.trace().source_file.clone(),
            Style::default().fg(TEXT_PRIMARY),
        ),
        Span::styled(
            format!("  (v{}) ", v.schema_version),
            Style::default().fg(TEXT_SECONDARY),
        ),
        badge,
        Span::styled("│ ", Style::default().fg(BORDER_HAIRLINE)),
        Span::styled(
            format!(
                "Timeline #{:02} · t={:02}/{:02} ({:.0}%)",
                cur.current_timeline_id(),
                cur.current_tick(),
                cur.active_timeline().max_tick,
                cur.progress_pct()
            ),
            Style::default()
                .fg(ACCENT_AMBER)
                .add_modifier(Modifier::BOLD),
        ),
    ]);

    let header = Paragraph::new(line).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(BORDER_HAIRLINE))
            .style(Style::default().bg(BG_SECONDARY)),
    );
    frame.render_widget(header, area);
}

fn render_timelines(frame: &mut Frame, area: ratatui::layout::Rect, app: &TuiApp) {
    let cur_id = app.session.cursor().current_timeline_id();
    let summaries = app.session.cursor().all_timeline_summaries();
    let items: Vec<ListItem> = summaries
        .iter()
        .enumerate()
        .map(|(idx, s)| {
            let (color, marker) = match &s.status {
                TimelineStatus::Active => (STATE_SUCCESS, "●"),
                TimelineStatus::Converged { .. } => (STATE_CYAN, "▲"),
                TimelineStatus::Pruned { .. } => (STATE_ERROR, "✕"),
            };
            let is_active = s.id == cur_id || idx == app.selected_timeline;
            let row_style = if is_active {
                Style::default().bg(BG_SURFACE)
            } else {
                Style::default().bg(BG_SECONDARY)
            };
            let line = Line::from(vec![
                Span::styled(format!(" {marker} "), Style::default().fg(color)),
                Span::styled(
                    format!("#{:02} ", s.id),
                    Style::default()
                        .fg(if is_active {
                            ACCENT_AMBER
                        } else {
                            TEXT_PRIMARY
                        })
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    format!("t=0..{:02}  {}", s.max_tick, s.status.label()),
                    Style::default().fg(TEXT_SECONDARY),
                ),
            ]);
            ListItem::new(line).style(row_style)
        })
        .collect();

    let list = List::new(items).block(
        Block::default()
            .title(Span::styled(
                " Timelines (j/k) ",
                Style::default().fg(ACCENT_AMBER),
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(BORDER_HAIRLINE))
            .style(Style::default().bg(BG_SECONDARY)),
    );
    frame.render_widget(list, area);
}

fn render_state_table(frame: &mut Frame, area: ratatui::layout::Rect, app: &TuiApp) {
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

    let mut rows = Vec::new();
    if let Some(snap) = cur.current_snapshot() {
        for (k, v) in &snap.values {
            let delta_cell = delta_map.get(k.as_str()).cloned().unwrap_or_default();
            let delta_style = if delta_cell.is_empty() {
                Style::default().fg(TEXT_SECONDARY)
            } else {
                Style::default().fg(ACCENT_AMBER)
            };
            rows.push(Row::new(vec![
                Cell::from(k.clone()).style(Style::default().fg(TEXT_PRIMARY)),
                Cell::from(v.display_string()).style(Style::default().fg(STATE_CYAN)),
                Cell::from(delta_cell).style(delta_style),
            ]));
        }
    }

    let watches = app.session.evaluate_watches();
    if !watches.is_empty() {
        rows.push(Row::new(vec![
            Cell::from("─ watches ─").style(Style::default().fg(ACCENT_AMBER)),
            Cell::from(format!("{} active", watches.len()))
                .style(Style::default().fg(TEXT_SECONDARY)),
            Cell::from("").style(Style::default()),
        ]));
        for (name, val) in &watches {
            rows.push(Row::new(vec![
                Cell::from(name.clone()).style(Style::default().fg(ACCENT_AMBER)),
                Cell::from(val.clone()).style(Style::default().fg(STATE_SUCCESS)),
                Cell::from("watch").style(Style::default().fg(TEXT_SECONDARY)),
            ]));
        }
    }

    if let Some(query) = &app.last_query {
        rows.push(Row::new(vec![
            Cell::from("─ query ─").style(Style::default().fg(ACCENT_AMBER)),
            Cell::from(format!("{} ({} hits)", query.query, query.count))
                .style(Style::default().fg(TEXT_SECONDARY)),
            Cell::from("").style(Style::default()),
        ]));
        for hit in query.hits.iter().take(4) {
            rows.push(Row::new(vec![
                Cell::from(format!(
                    "{} #{:02} t={}",
                    hit.marker, hit.timeline_id, hit.tick
                ))
                .style(Style::default().fg(TEXT_PRIMARY)),
                Cell::from(hit.summary.clone()).style(Style::default().fg(TEXT_SECONDARY)),
                Cell::from("").style(Style::default()),
            ]));
        }
    }

    let table = Table::new(
        rows,
        [
            Constraint::Percentage(28),
            Constraint::Percentage(36),
            Constraint::Percentage(36),
        ],
    )
    .header(
        Row::new(vec!["Variable", "Value", "Delta (t-1 → t)"])
            .style(
                Style::default()
                    .fg(ACCENT_AMBER)
                    .add_modifier(Modifier::BOLD),
            )
            .bottom_margin(1),
    )
    .block(
        Block::default()
            .title(Span::styled(
                " State Snapshot (h/l step) ",
                Style::default().fg(ACCENT_AMBER),
            ))
            .borders(Borders::ALL)
            .border_style(Style::default().fg(BORDER_HAIRLINE))
            .style(Style::default().bg(BG_SECONDARY)),
    );

    frame.render_widget(table, area);
}

fn render_footer(frame: &mut Frame, area: ratatui::layout::Rect, app: &TuiApp) {
    let cur = app.session.cursor();
    let root_hash = cur
        .current_snapshot()
        .map(|s| s.root_hash.as_str())
        .unwrap_or("<none>");
    let bps = cur.breakpoints().len();

    let prompt_line = match app.prompt_mode {
        PromptMode::Normal => Line::from(vec![
            Span::styled(" [h/l] Step ", Style::default().fg(TEXT_SECONDARY)),
            Span::styled("[j/k] Timeline ", Style::default().fg(TEXT_SECONDARY)),
            Span::styled("[c/r] Continue/Rev ", Style::default().fg(TEXT_SECONDARY)),
            Span::styled("[g] Goto ", Style::default().fg(TEXT_SECONDARY)),
            Span::styled("[b] Breakpoint ", Style::default().fg(TEXT_SECONDARY)),
            Span::styled("[w] Watch ", Style::default().fg(TEXT_SECONDARY)),
            Span::styled("[/] Query ", Style::default().fg(TEXT_SECONDARY)),
            Span::styled("[?] Help ", Style::default().fg(TEXT_SECONDARY)),
            Span::styled("[q] Quit   ", Style::default().fg(TEXT_SECONDARY)),
            Span::styled(&app.status_message, Style::default().fg(ACCENT_AMBER)),
        ]),
        PromptMode::Breakpoint => Line::from(vec![
            Span::styled(" Breakpoint> ", Style::default().fg(ACCENT_AMBER)),
            Span::styled(&app.input_buffer, Style::default().fg(TEXT_PRIMARY)),
        ]),
        PromptMode::Query => Line::from(vec![
            Span::styled(" Query> ", Style::default().fg(ACCENT_AMBER)),
            Span::styled(&app.input_buffer, Style::default().fg(TEXT_PRIMARY)),
        ]),
        PromptMode::GotoTick => Line::from(vec![
            Span::styled(" Goto Tick> ", Style::default().fg(ACCENT_AMBER)),
            Span::styled(&app.input_buffer, Style::default().fg(TEXT_PRIMARY)),
        ]),
        PromptMode::Watch => Line::from(vec![
            Span::styled(
                " Watch (name=expr or expr)> ",
                Style::default().fg(ACCENT_AMBER),
            ),
            Span::styled(&app.input_buffer, Style::default().fg(TEXT_PRIMARY)),
        ]),
        PromptMode::SetBookmark => Line::from(vec![
            Span::styled(" Bookmark key (a-z)> ", Style::default().fg(ACCENT_AMBER)),
            Span::styled(&app.input_buffer, Style::default().fg(TEXT_PRIMARY)),
        ]),
        PromptMode::JumpBookmark => Line::from(vec![
            Span::styled(" Jump bookmark (a-z)> ", Style::default().fg(ACCENT_AMBER)),
            Span::styled(&app.input_buffer, Style::default().fg(TEXT_PRIMARY)),
        ]),
        PromptMode::CommandPalette => Line::from(vec![
            Span::styled(" :> ", Style::default().fg(ACCENT_AMBER)),
            Span::styled(&app.input_buffer, Style::default().fg(TEXT_PRIMARY)),
        ]),
    };

    let text = vec![
        Line::from(vec![
            Span::styled(" Merkle Root: ", Style::default().fg(TEXT_SECONDARY)),
            Span::styled(root_hash, Style::default().fg(STATE_SUCCESS)),
            Span::styled(
                format!("   Breakpoints: {bps}"),
                Style::default().fg(TEXT_SECONDARY),
            ),
        ]),
        prompt_line,
    ];

    let footer = Paragraph::new(text).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(BORDER_HAIRLINE))
            .style(Style::default().bg(BG_SECONDARY)),
    );
    frame.render_widget(footer, area);
}
