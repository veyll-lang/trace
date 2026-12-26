use crossterm::event::{KeyCode, KeyEvent};
use trace_core::{execute_query, parse_breakpoint, QueryResult};
use trace_engine::TraceSession;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptMode {
    Normal,
    Breakpoint,
    Query,
    GotoTick,
    Watch,
}

pub struct TuiApp {
    pub session: TraceSession,
    pub selected_timeline: usize,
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
        Self {
            session,
            selected_timeline: 0,
            prompt_mode: PromptMode::Normal,
            input_buffer: String::new(),
            status_message,
            last_query: None,
            show_help: false,
            should_quit: false,
        }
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
            KeyCode::Char('b') => {
                self.prompt_mode = PromptMode::Breakpoint;
                self.input_buffer.clear();
            }
            KeyCode::Char('/') => {
                self.prompt_mode = PromptMode::Query;
                self.input_buffer.clear();
            }
            KeyCode::Char('g') => {
                self.prompt_mode = PromptMode::GotoTick;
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
                    PromptMode::Normal => {}
                }
            }
            _ => {}
        }
    }
}
