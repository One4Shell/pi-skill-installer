mod app;
mod conflict;
mod render;
mod terminal;

use std::io::{self, IsTerminal, Stdout};
use std::path::Path;

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::catalog::SkillEntry;
use crate::install::PlannedInstall;

pub use app::{App, AppAction, Key};
pub use conflict::ConflictChoice;
use render::draw;
use terminal::{install_panic_hook, TerminalGuard};

pub fn run_tui(
    entries: &[SkillEntry],
    project_root: &Path,
) -> Result<Option<Vec<PlannedInstall>>, String> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("stdin and stdout must be an interactive terminal".to_string());
    }

    install_panic_hook();
    let mut app = App::new(entries, project_root.to_path_buf());
    let (mut guard, mut terminal) = TerminalGuard::enter()?;

    let result = event_loop(&mut terminal, &mut app);
    guard.restore();
    result
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    app: &mut App<'_>,
) -> Result<Option<Vec<PlannedInstall>>, String> {
    loop {
        terminal
            .draw(|frame| draw(frame, app))
            .map_err(|error| format!("TUI draw failed: {error}"))?;

        let action = match event::read() {
            Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => app.handle_key(map_key(key)),
            Ok(_) => AppAction::Continue,
            Err(error) => return Err(format!("failed to read terminal events: {error}")),
        };

        match action {
            AppAction::Continue => {}
            AppAction::Quit => return Ok(None),
            AppAction::Install(plan) => return Ok(Some(plan)),
        }
    }
}

fn map_key(key: KeyEvent) -> Key {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return Key::CtrlC;
    }

    match key.code {
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Tab => {
            if key.modifiers.contains(KeyModifiers::SHIFT) {
                Key::BackTab
            } else {
                Key::Tab
            }
        }
        KeyCode::BackTab => Key::BackTab,
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Esc,
        KeyCode::Char(character) => Key::Char(character),
        _ => Key::Other,
    }
}
