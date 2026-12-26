use crate::theme::ThemeMode;
use crossterm::event::{KeyCode, KeyEvent};
use std::collections::{BTreeMap, BTreeSet};
use trace_core::{execute_query, parse_breakpoint, QueryResult, StateValue};
use trace_engine::TraceSession;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptMode {
    Normal,
    Breakpoint,
    Query,
    GotoTick,
    Watch,
    SetBookmark,
    JumpBookmark,
    CommandPalette,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CenterView {
    StateTree,
    DiffPane,
    ConstraintMatrix,
}

impl CenterView {
    pub fn next(self) -> Self {
        match self {
            CenterView::StateTree => CenterView::DiffPane,
            CenterView::DiffPane => CenterView::ConstraintMatrix,
            CenterView::ConstraintMatrix => CenterView::StateTree,
        }
    }
}

/// Flattened row of a collapsible composite state tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateTreeRow {
    pub depth: usize,
    pub path: String,
    pub label: String,
    pub value_summary: String,
    pub is_composite: bool,
    pub is_expanded: bool,
}

/// Flatten `BTreeMap<String, StateValue>` into collapsible tree rows for `Struct`, `Enum`, `Map`, `List`, and `Tuple`.
pub fn flatten_state_tree(
    values: &BTreeMap<String, StateValue>,
    expanded: &BTreeSet<String>,
) -> Vec<StateTreeRow> {
    let mut rows = Vec::new();
    for (k, v) in values {
        push_tree_row(&mut rows, 0, k, k, v, expanded);
    }
    rows
}

fn push_tree_row(
    rows: &mut Vec<StateTreeRow>,
    depth: usize,
    path: &str,
    label: &str,
    val: &StateValue,
    expanded: &BTreeSet<String>,
) {
    let is_composite = matches!(
        val,
        StateValue::List(_)
            | StateValue::Tuple(_)
            | StateValue::Map(_)
            | StateValue::Struct { .. }
            | StateValue::Enum { .. }
    );
    let is_expanded = is_composite && expanded.contains(path);
    rows.push(StateTreeRow {
        depth,
        path: path.to_string(),
        label: label.to_string(),
        value_summary: val.display_string(),
        is_composite,
        is_expanded,
    });

    if !is_expanded {
        return;
    }

    match val {
        StateValue::List(items) | StateValue::Tuple(items) => {
            for (i, item) in items.iter().enumerate() {
                let child_path = format!("{path}[{i}]");
                let child_label = format!("[{i}]");
                push_tree_row(rows, depth + 1, &child_path, &child_label, item, expanded);
            }
        }
        StateValue::Map(map) | StateValue::Struct { fields: map, .. } => {
            for (k, v) in map {
                let child_path = format!("{path}.{k}");
                push_tree_row(rows, depth + 1, &child_path, k, v, expanded);
            }
        }
        StateValue::Enum { payload, .. } => {
            for (i, item) in payload.iter().enumerate() {
                let child_path = format!("{path}[{i}]");
                let child_label = format!("[{i}]");
                push_tree_row(rows, depth + 1, &child_path, &child_label, item, expanded);
            }
        }
        _ => {}
    }
}

pub struct TuiApp {
    pub session: TraceSession,
    pub selected_timeline: usize,
    pub compare_timeline_id: Option<u64>,
    pub center_view: CenterView,
    pub theme_mode: ThemeMode,
    pub expanded_paths: BTreeSet<String>,
    pub selected_state_row: usize,
    pub bookmarks: BTreeMap<char, (u64, i64)>,
    pub query_hit_idx: usize,
    pub last_clipboard: Option<String>,
    pub prompt_mode: PromptMode,
    pub input_buffer: String,
    pub status_message: String,
    pub last_query: Option<QueryResult>,
    pub show_help: bool,
    pub should_quit: bool,
}

impl TuiApp {
    pub fn new(session: TraceSession) -> Self {
        let verified = session.verification().valid;
        let ticks = session.verification().verified_ticks;
        let status_message = if verified {
            format!("● Merkle verified ({ticks} ticks). Ready.")
        } else {
            format!(
                "✕ Integrity failure ({} mismatch(es))!",
                session.verification().mismatches.len()
            )
        };
        let cur_id = session.cursor().current_timeline_id();
        let compare_timeline_id = session
            .cursor()
            .timeline_ids()
            .into_iter()
            .find(|&id| id != cur_id);

        Self {
            session,
            selected_timeline: 0,
            compare_timeline_id,
            center_view: CenterView::StateTree,
            theme_mode: ThemeMode::default_from_env(),
            expanded_paths: BTreeSet::new(),
            selected_state_row: 0,
            bookmarks: BTreeMap::new(),
            query_hit_idx: 0,
            last_clipboard: None,
            prompt_mode: PromptMode::Normal,
            input_buffer: String::new(),
            status_message,
            last_query: None,
            show_help: false,
            should_quit: false,
        }
    }

    pub fn current_tree_rows(&self) -> Vec<StateTreeRow> {
        self.session
            .cursor()
            .current_snapshot()
            .map(|s| flatten_state_tree(&s.values, &self.expanded_paths))
            .unwrap_or_default()
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if self.prompt_mode != PromptMode::Normal {
            self.handle_prompt_key(key);
            return;
        }

        if self.show_help {
            if matches!(
                key.code,
                KeyCode::Char('?') | KeyCode::Esc | KeyCode::Char('q')
            ) {
                self.show_help = false;
            }
            return;
        }

        match key.code {
            KeyCode::Char('?') => {
                self.show_help = true;
            }
            KeyCode::Char('q') | KeyCode::Esc => {
                self.should_quit = true;
            }
            KeyCode::Tab => {
                self.center_view = self.center_view.next();
            }
            KeyCode::Char('1') => self.center_view = CenterView::StateTree,
            KeyCode::Char('2') | KeyCode::Char('d') => self.center_view = CenterView::DiffPane,
            KeyCode::Char('3') | KeyCode::Char('M') => {
                self.center_view = CenterView::ConstraintMatrix;
            }
            KeyCode::Char('D') => {
                self.cycle_compare_timeline();
            }
            KeyCode::Char('t') => {
                self.theme_mode = self.theme_mode.toggle();
                self.status_message = format!("Theme: {}", self.theme_mode.label());
            }
            KeyCode::Char(']') => {
                let rows = self.current_tree_rows();
                if !rows.is_empty() {
                    self.selected_state_row = (self.selected_state_row + 1).min(rows.len() - 1);
                }
            }
            KeyCode::Char('[') => {
                self.selected_state_row = self.selected_state_row.saturating_sub(1);
            }
            KeyCode::Char(' ') | KeyCode::Enter => {
                self.toggle_selected_tree_row();
            }
            KeyCode::Right | KeyCode::Char('l') => {
                if let Some(mv) = self.session.cursor_mut().step_forward() {
                    self.status_message = match mv.breakpoint_hit {
                        Some(bp) => format!("● Breakpoint hit at t={}: {bp}", mv.to_tick),
                        None => format!("→ Stepped to t={}", mv.to_tick),
                    };
                } else {
                    self.status_message = "At final tick of timeline.".to_string();
                }
            }
            KeyCode::Left | KeyCode::Char('h') => {
                if let Some(mv) = self.session.cursor_mut().step_back() {
                    self.status_message = match mv.breakpoint_hit {
                        Some(bp) => format!("● Breakpoint hit at t={}: {bp}", mv.to_tick),
                        None => format!("← Reversed to t={}", mv.to_tick),
                    };
                } else {
                    self.status_message = "At initial tick t=0.".to_string();
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.select_adjacent_timeline(1);
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.select_adjacent_timeline(-1);
            }
            KeyCode::Char('c') => {
                let moves = self.session.cursor_mut().continue_forward();
                if let Some(last) = moves.last() {
                    self.status_message = match &last.breakpoint_hit {
                        Some(bp) => format!("● Breakpoint hit at t={}: {bp}", last.to_tick),
                        None => format!("Continued to t={}", last.to_tick),
                    };
                } else {
                    self.status_message = "Already at end of timeline.".to_string();
                }
            }
            KeyCode::Char('r') => {
                let moves = self.session.cursor_mut().reverse_continue();
                if let Some(last) = moves.last() {
                    self.status_message = match &last.breakpoint_hit {
                        Some(bp) => format!("● Breakpoint hit at t={}: {bp}", last.to_tick),
                        None => format!("Reversed to t={}", last.to_tick),
                    };
                } else {
                    self.status_message = "Already at t=0.".to_string();
                }
            }
            KeyCode::Char('g') => {
                self.prompt_mode = PromptMode::GotoTick;
                self.input_buffer.clear();
            }
            KeyCode::Char('b') => {
                self.prompt_mode = PromptMode::Breakpoint;
                self.input_buffer.clear();
            }
            KeyCode::Char('w') => {
                self.prompt_mode = PromptMode::Watch;
                self.input_buffer.clear();
            }
            KeyCode::Char('W') => {
                self.session.clear_watches();
                self.status_message = "Cleared all watches.".to_string();
            }
            KeyCode::Char('/') => {
                self.prompt_mode = PromptMode::Query;
                self.input_buffer.clear();
            }
            KeyCode::Char('n') => {
                if let Some(first_key) = self
                    .session
                    .cursor()
                    .current_snapshot()
                    .and_then(|s| s.values.keys().next().cloned())
                {
                    if let Some(mv) = self.session.cursor_mut().goto_next_change(&first_key) {
                        self.status_message =
                            format!("→ Next change of {first_key} at t={}", mv.to_tick);
                    } else {
                        self.status_message = format!("No later change for {first_key}.");
                    }
                }
            }
            KeyCode::Char('p') => {
                if let Some(first_key) = self
                    .session
                    .cursor()
                    .current_snapshot()
                    .and_then(|s| s.values.keys().next().cloned())
                {
                    if let Some(mv) = self.session.cursor_mut().goto_prev_change(&first_key) {
                        self.status_message =
                            format!("← Prev change of {first_key} at t={}", mv.to_tick);
                    } else {
                        self.status_message = format!("No earlier change for {first_key}.");
                    }
                }
            }
            _ => {}
        }
    }

    fn toggle_selected_tree_row(&mut self) {
        let rows = self.current_tree_rows();
        if let Some(row) = rows.get(self.selected_state_row) {
            if row.is_composite {
                if self.expanded_paths.contains(&row.path) {
                    self.expanded_paths.remove(&row.path);
                } else {
                    self.expanded_paths.insert(row.path.clone());
                }
            }
        }
    }

    fn cycle_compare_timeline(&mut self) {
        let ids = self.session.cursor().timeline_ids();
        if ids.is_empty() {
            return;
        }
        let next = match self.compare_timeline_id {
            None => ids.first().copied(),
            Some(cur) => {
                let pos = ids.iter().position(|&id| id == cur).unwrap_or(0);
                Some(ids[(pos + 1) % ids.len()])
            }
        };
        self.compare_timeline_id = next;
        if let Some(id) = next {
            self.status_message = format!("Diff comparing against timeline #{id:02}");
        }
    }

    fn select_adjacent_timeline(&mut self, delta: isize) {
        let summaries = self.session.cursor().all_timeline_summaries();
        if summaries.is_empty() {
            return;
        }
        let len = summaries.len() as isize;
        let next_idx = (self.selected_timeline as isize + delta).clamp(0, len - 1) as usize;
        self.selected_timeline = next_idx;
        let summary = &summaries[next_idx];
        if summary.has_snapshots {
            match self.session.cursor_mut().switch_timeline(summary.id) {
                Ok(_) => {
                    self.status_message = format!(
                        "Switched to timeline #{:02} {}",
                        summary.id,
                        summary.status.marker()
                    );
                }
                Err(e) => {
                    self.status_message = e.to_string();
                }
            }
        } else {
            self.status_message = format!(
                "Timeline #{:02} was {} (no post-prune snapshots)",
                summary.id,
                summary.status.label()
            );
        }
    }

    fn handle_prompt_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.prompt_mode = PromptMode::Normal;
                self.input_buffer.clear();
                self.status_message = "Cancelled.".to_string();
            }
            KeyCode::Backspace => {
                self.input_buffer.pop();
            }
            KeyCode::Char(c) => {
                self.input_buffer.push(c);
            }
            KeyCode::Enter => {
                let input = self.input_buffer.trim().to_string();
                let mode = self.prompt_mode;
                self.prompt_mode = PromptMode::Normal;
                self.input_buffer.clear();
                match mode {
                    PromptMode::Breakpoint => {
                        if input.is_empty() {
                            return;
                        }
                        match parse_breakpoint(&input) {
                            Ok(bp) => {
                                let label = bp.to_string();
                                self.session.cursor_mut().add_breakpoint(bp);
                                self.status_message = format!("Added breakpoint: {label}");
                            }
                            Err(e) => {
                                self.status_message = e.to_string();
                            }
                        }
                    }
                    PromptMode::Query => {
                        if input.is_empty() {
                            self.last_query = None;
                            return;
                        }
                        match execute_query(self.session.trace(), &input) {
                            Ok(res) => {
                                self.query_hit_idx = 0;
                                self.status_message =
                                    format!("Query '{}' matched {} hit(s)", res.query, res.count);
                                self.last_query = Some(res);
                            }
                            Err(e) => {
                                self.status_message = e.to_string();
                            }
                        }
                    }
                    PromptMode::GotoTick => {
                        if let Ok(tick) = input.parse::<i64>() {
                            match self.session.cursor_mut().goto_tick(tick) {
                                Ok(mv) => {
                                    self.status_message = format!("Jumped to t={}", mv.to_tick);
                                }
                                Err(e) => {
                                    self.status_message = e.to_string();
                                }
                            }
                        } else {
                            self.status_message = format!("Invalid tick '{input}'");
                        }
                    }
                    PromptMode::Watch => {
                        if input.is_empty() {
                            return;
                        }
                        let (name, expr) = if let Some((n, e)) = input.split_once('=') {
                            (n.trim().to_string(), e.trim().to_string())
                        } else {
                            (input.clone(), input.clone())
                        };
                        self.session.add_watch(&name, &expr);
                        self.status_message = format!("Added watch: {name} = {expr}");
                    }
                    PromptMode::SetBookmark
                    | PromptMode::JumpBookmark
                    | PromptMode::CommandPalette
                    | PromptMode::Normal => {}
                }
            }
            _ => {}
        }
    }
}
