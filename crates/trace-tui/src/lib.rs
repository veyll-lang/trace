pub mod app;
pub mod theme;
pub mod ui;

use anyhow::Result;
use app::TuiApp;
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use std::io;
use std::path::Path;
use std::time::Duration;
use trace_engine::TraceSession;

/// Launch the interactive Ratatui temporal debugger on a `.vyltrace` or `.vyl` file.
pub fn run_tui(path: &Path) -> Result<()> {
    run_tui_with_retention(path, None)
}

/// Launch the interactive Ratatui temporal debugger with an optional `--max-ticks` ring-buffer limit.
pub fn run_tui_with_retention(path: &Path, max_ticks: Option<usize>) -> Result<()> {
    let session = TraceSession::open_file_with_retention(path, max_ticks)?;
    let mut app = TuiApp::new(session);

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let res = run_event_loop(&mut terminal, &mut app);

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    res
}

fn run_event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut TuiApp,
) -> Result<()> {
    loop {
        terminal.draw(|f| ui::render(f, app))?;
        if app.should_quit {
            break;
        }
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                if key.kind == KeyEventKind::Press {
                    app.handle_key(key);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::backend::TestBackend;
    use std::path::PathBuf;

    #[test]
    fn test_tui_app_navigation_and_render() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("ledger.vyltrace");
        let session = TraceSession::open_file(&fixture).unwrap();
        let mut app = TuiApp::new(session);

        assert_eq!(app.session.cursor().current_tick(), 0);
        app.handle_key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE));
        assert_eq!(app.session.cursor().current_tick(), 1);
        app.handle_key(KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE));
        assert_eq!(app.session.cursor().current_tick(), 0);

        app.handle_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::NONE));
        for ch in "bal_delta=delta(Balance)".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.session.watches().len(), 1);

        app.handle_key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE));
        assert!(app.show_help);

        let backend = TestBackend::new(100, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| ui::render(f, &app)).unwrap();

        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(!app.show_help);

        app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
        assert!(app.session.cursor().current_tick() > 0);
        app.handle_key(KeyEvent::new(KeyCode::Char('p'), KeyModifiers::NONE));
    }

    #[test]
    fn test_v050_tui_workbench_views_bookmarks_palette_and_copy() {
        let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("fixtures")
            .join("ledger.vyltrace");
        let session = TraceSession::open_file(&fixture).unwrap();
        let mut app = TuiApp::new(session);

        // Theme toggle
        let initial_theme = app.theme_mode;
        app.handle_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE));
        assert_eq!(app.theme_mode, initial_theme.toggle());

        // Bookmark at t=1
        app.handle_key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE));
        assert_eq!(app.session.cursor().current_tick(), 1);
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.bookmarks.contains_key(&'a'));

        // Step away, then jump back via 'a
        app.handle_key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE));
        assert_eq!(app.session.cursor().current_tick(), 2);
        app.handle_key(KeyEvent::new(KeyCode::Char('\''), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.session.cursor().current_tick(), 1);

        // Snapshot copy JSON & Markdown
        app.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(app
            .last_clipboard
            .as_deref()
            .unwrap()
            .contains("\"tick\": 1"));
        app.handle_key(KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::NONE));
        assert!(app
            .last_clipboard
            .as_deref()
            .unwrap()
            .contains("### Timeline"));

        // Command palette switch to diff & matrix & render all 3 views
        let backend = TestBackend::new(110, 32);
        let mut terminal = Terminal::new(backend).unwrap();
        for cmd in [":diff", ":matrix", ":state"] {
            app.handle_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::NONE));
            for ch in cmd.chars() {
                app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
            }
            app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            terminal.draw(|f| ui::render(f, &app)).unwrap();
        }

        // Composite tree flatten & expand
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("Inner".to_string(), trace_core::StateValue::Int(7));
        let mut root_map = std::collections::BTreeMap::new();
        root_map.insert(
            "Acct".to_string(),
            trace_core::StateValue::Struct {
                name: "Acct".to_string(),
                fields,
            },
        );
        let mut expanded = std::collections::BTreeSet::new();
        assert_eq!(app::flatten_state_tree(&root_map, &expanded).len(), 1);
        expanded.insert("Acct".to_string());
        assert_eq!(app::flatten_state_tree(&root_map, &expanded).len(), 2);

        // Palette :goto 2 and X clear bookmarks
        app.handle_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::NONE));
        for ch in "goto 2".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.session.cursor().current_tick(), 2);

        // :bookmarks lists active bookmark 'a', then Home/End jump, then X clears
        app.handle_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::NONE));
        for ch in "bookmarks".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.status_message.contains("Bookmarks: a:#"));

        app.handle_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::NONE));
        for ch in "explain".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.status_message.contains("contributing steps"));

        app.handle_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::NONE));
        for ch in "audit".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(app.status_message.contains("● VERIFIED"));

        // Tab autocomplete in CommandPalette + Up history recall
        app.handle_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.input_buffer, "explain");
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));

        app.handle_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(app.input_buffer, "audit");
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));

        app.handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE));
        assert_eq!(app.session.cursor().current_tick(), 0);
        app.handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
        assert_eq!(
            app.session.cursor().current_tick(),
            app.session.cursor().active_timeline().max_tick
        );

        app.handle_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE));
        assert!(app.bookmarks.is_empty());
    }
}
