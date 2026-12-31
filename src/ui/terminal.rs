use std::io::{self, Stdout};
use std::sync::Once;

use crossterm::cursor::{Hide, Show};
use crossterm::execute;
use crossterm::style::ResetColor;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

static PANIC_HOOK: Once = Once::new();

pub(crate) fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = disable_raw_mode();
            let _ = execute!(io::stdout(), LeaveAlternateScreen, Show, ResetColor);
            previous(info);
        }));
    });
}

pub(crate) struct TerminalGuard {
    active: bool,
}

impl TerminalGuard {
    pub(crate) fn enter() -> Result<(Self, Terminal<CrosstermBackend<Stdout>>), String> {
        let mut guard = Self { active: false };
        enable_raw_mode().map_err(|error| format!("raw mode failed: {error}"))?;
        guard.active = true;

        if let Err(error) = execute!(io::stdout(), EnterAlternateScreen, Hide) {
            guard.restore();
            return Err(format!("failed to enter alternate screen: {error}"));
        }

        let backend = CrosstermBackend::new(io::stdout());
        let terminal = match Terminal::new(backend) {
            Ok(mut terminal) => {
                if let Err(error) = terminal.clear() {
                    guard.restore();
                    return Err(format!("failed to clear terminal: {error}"));
                }
                terminal
            }
            Err(error) => {
                guard.restore();
                return Err(format!("failed to initialize terminal: {error}"));
            }
        };

        Ok((guard, terminal))
    }

    pub(crate) fn restore(&mut self) {
        if self.active {
            let _ = disable_raw_mode();
            let _ = execute!(io::stdout(), LeaveAlternateScreen, Show, ResetColor);
            self.active = false;
        }
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        self.restore();
    }
}
