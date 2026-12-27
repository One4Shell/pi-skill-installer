use std::collections::VecDeque;
use std::io::{self, IsTerminal, Stdout};
use std::path::{Path, PathBuf};
use std::sync::Once;

use crossterm::cursor::{Hide, Show};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::style::ResetColor;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap};
use ratatui::{Frame, Terminal};

use crate::catalog::{InstallKind, SkillEntry};
use crate::install::{find_conflicts, PlannedInstall};
use crate::selection::SelectionState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictChoice {
    Skip,
    Overwrite,
    Abort,
}

impl ConflictChoice {
    const ALL: [Self; 3] = [Self::Skip, Self::Overwrite, Self::Abort];

    fn label(self) -> &'static str {
        match self {
            Self::Skip => "Skip",
            Self::Overwrite => "Overwrite",
            Self::Abort => "Abort",
        }
    }

    fn next(self) -> Self {
        match self {
            Self::Skip => Self::Overwrite,
            Self::Overwrite => Self::Abort,
            Self::Abort => Self::Skip,
        }
    }

    fn previous(self) -> Self {
        match self {
            Self::Skip => Self::Abort,
            Self::Overwrite => Self::Skip,
            Self::Abort => Self::Overwrite,
        }
    }
}

#[derive(Debug)]
pub enum AppAction {
    Continue,
    Quit,
    Install(Vec<PlannedInstall>),
}

#[derive(Debug)]
struct PendingConflict {
    slot: usize,
    entry: SkillEntry,
    paths: Vec<PathBuf>,
}

#[derive(Debug)]
enum Mode {
    Select,
    Conflict {
        slot: usize,
        entry: SkillEntry,
        paths: Vec<PathBuf>,
    },
}

pub struct App<'a> {
    entries: &'a [SkillEntry],
    categories: Vec<String>,
    tab_index: usize,
    tab_cursors: Vec<usize>,
    tab_scrolls: Vec<usize>,
    selection: SelectionState,
    status: Option<String>,
    mode: Mode,
    project_root: PathBuf,
    pending_plan: Vec<Option<PlannedInstall>>,
    pending_conflicts: VecDeque<PendingConflict>,
    conflict_choice: ConflictChoice,
}

impl<'a> App<'a> {
    pub fn new(entries: &'a [SkillEntry], project_root: PathBuf) -> Self {
        let mut categories: Vec<String> = Vec::new();
        for entry in entries {
            if !categories.contains(&entry.category) {
                categories.push(entry.category.clone());
            }
        }
        let tab_count = 1 + categories.len();
        Self {
            entries,
            categories,
            tab_index: 0,
            tab_cursors: vec![0; tab_count],
            tab_scrolls: vec![0; tab_count],
            selection: SelectionState::new(entries.len()),
            status: None,
            mode: Mode::Select,
            project_root,
            pending_plan: Vec::new(),
            pending_conflicts: VecDeque::new(),
            conflict_choice: ConflictChoice::Skip,
        }
    }

    fn tab_count(&self) -> usize {
        1 + self.categories.len()
    }

    fn tab_label(&self, tab_index: usize) -> &str {
        if tab_index == 0 {
            "All"
        } else {
            &self.categories[tab_index - 1]
        }
    }

    fn visible_indices(&self) -> Vec<usize> {
        if self.tab_index == 0 {
            return (0..self.entries.len()).collect();
        }
        let category = &self.categories[self.tab_index - 1];
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| &entry.category == category)
            .map(|(index, _)| index)
            .collect()
    }

    fn switch_tab(&mut self, delta: isize) {
        let total = self.tab_count();
        if total <= 1 {
            return;
        }
        self.tab_cursors[self.tab_index] = self.selection.cursor();
        self.tab_index = (self.tab_index as isize + delta).rem_euclid(total as isize) as usize;
        let visible = self.visible_indices();
        if let Some(&first) = visible.first() {
            let remembered = self.tab_cursors[self.tab_index];
            let target = if visible.contains(&remembered) {
                remembered
            } else {
                first
            };
            self.selection.set_cursor(target);
        }
        self.status = None;
    }

    fn move_cursor(&mut self, delta: isize) {
        let visible = self.visible_indices();
        if visible.is_empty() {
            return;
        }
        let current = self.selection.cursor();
        let position = visible
            .iter()
            .position(|&index| index == current)
            .unwrap_or(0);
        let next = (position as isize + delta).clamp(0, visible.len() as isize - 1) as usize;
        self.selection.set_cursor(visible[next]);
    }

    fn selected_entries(&self) -> Vec<SkillEntry> {
        self.selection
            .selected_indices()
            .into_iter()
            .map(|index| self.entries[index].clone())
            .collect()
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> AppAction {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            return AppAction::Quit;
        }

        match self.mode {
            Mode::Select => self.handle_select_key(key),
            Mode::Conflict { .. } => self.handle_conflict_key(key),
        }
    }

    fn handle_select_key(&mut self, key: KeyEvent) -> AppAction {
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => AppAction::Quit,
            KeyCode::Up | KeyCode::Char('k') => {
                self.move_cursor(-1);
                AppAction::Continue
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.move_cursor(1);
                AppAction::Continue
            }
            KeyCode::Left => {
                self.switch_tab(-1);
                AppAction::Continue
            }
            KeyCode::Right => {
                self.switch_tab(1);
                AppAction::Continue
            }
            KeyCode::Tab => {
                let delta = if key.modifiers.contains(KeyModifiers::SHIFT) {
                    -1
                } else {
                    1
                };
                self.switch_tab(delta);
                AppAction::Continue
            }
            KeyCode::BackTab => {
                self.switch_tab(-1);
                AppAction::Continue
            }
            KeyCode::Char(' ') => {
                self.selection.toggle_current();
                self.status = None;
                AppAction::Continue
            }
            KeyCode::Enter => self.begin_preflight(),
            _ => AppAction::Continue,
        }
    }

    fn begin_preflight(&mut self) -> AppAction {
        let selected = self.selected_entries();
        if selected.is_empty() {
            self.status = Some("Select at least one resource before pressing ENTER.".to_string());
            return AppAction::Continue;
        }

        let mut plan = vec![None; selected.len()];
        let mut conflicts = VecDeque::new();

        for (slot, entry) in selected.into_iter().enumerate() {
            match &entry.install {
                InstallKind::NpxSkill { skill, .. } => {
                    let paths = find_conflicts(&self.project_root, skill);
                    if paths.is_empty() {
                        plan[slot] = Some(PlannedInstall::Run {
                            entry,
                            overwrite_paths: Vec::new(),
                        });
                    } else {
                        conflicts.push_back(PendingConflict { slot, entry, paths });
                    }
                }
                InstallKind::PiSkill { .. } | InstallKind::Extension { .. } => {
                    plan[slot] = Some(PlannedInstall::Run {
                        entry,
                        overwrite_paths: Vec::new(),
                    });
                }
            }
        }

        if conflicts.is_empty() {
            return AppAction::Install(finish_plan(plan));
        }

        self.pending_plan = plan;
        self.pending_conflicts = conflicts;
        self.status = None;
        self.show_next_conflict();
        AppAction::Continue
    }

    fn show_next_conflict(&mut self) {
        if let Some(conflict) = self.pending_conflicts.pop_front() {
            self.conflict_choice = ConflictChoice::Skip;
            self.mode = Mode::Conflict {
                slot: conflict.slot,
                entry: conflict.entry,
                paths: conflict.paths,
            };
        }
    }

    fn handle_conflict_key(&mut self, key: KeyEvent) -> AppAction {
        if matches!(key.code, KeyCode::Esc) {
            return self.resolve_conflict(ConflictChoice::Abort);
        }

        match key.code {
            KeyCode::Left | KeyCode::Char('h') => {
                self.conflict_choice = self.conflict_choice.previous();
                AppAction::Continue
            }
            KeyCode::Right | KeyCode::Char('l') | KeyCode::Tab => {
                self.conflict_choice = self.conflict_choice.next();
                AppAction::Continue
            }
            KeyCode::Char('s') => self.resolve_conflict(ConflictChoice::Skip),
            KeyCode::Char('o') | KeyCode::Char('r') => {
                self.resolve_conflict(ConflictChoice::Overwrite)
            }
            KeyCode::Char('a') => self.resolve_conflict(ConflictChoice::Abort),
            KeyCode::Enter => self.resolve_conflict(self.conflict_choice),
            _ => AppAction::Continue,
        }
    }

    fn resolve_conflict(&mut self, choice: ConflictChoice) -> AppAction {
        let (slot, entry, paths) = match std::mem::replace(&mut self.mode, Mode::Select) {
            Mode::Conflict { slot, entry, paths } => (slot, entry, paths),
            Mode::Select => return AppAction::Continue,
        };

        match choice {
            ConflictChoice::Abort => {
                self.pending_plan.clear();
                self.pending_conflicts.clear();
                self.status =
                    Some("Installation cancelled. Your selections were preserved.".to_string());
                return AppAction::Continue;
            }
            ConflictChoice::Skip => {
                self.pending_plan[slot] = Some(PlannedInstall::Skip {
                    entry,
                    reason: "conflict: skill already exists in the project".to_string(),
                });
            }
            ConflictChoice::Overwrite => {
                self.pending_plan[slot] = Some(PlannedInstall::Run {
                    entry,
                    overwrite_paths: paths,
                });
            }
        }

        if self.pending_conflicts.is_empty() {
            let plan = finish_plan(std::mem::take(&mut self.pending_plan));
            AppAction::Install(plan)
        } else {
            self.show_next_conflict();
            AppAction::Continue
        }
    }

    fn relative_path<'b>(&'b self, path: &'b Path) -> &'b Path {
        path.strip_prefix(&self.project_root).unwrap_or(path)
    }
}

fn finish_plan(plan: Vec<Option<PlannedInstall>>) -> Vec<PlannedInstall> {
    plan.into_iter()
        .map(|item| item.expect("preflight must fill every entry"))
        .collect()
}

static PANIC_HOOK: Once = Once::new();

fn install_panic_hook() {
    PANIC_HOOK.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = disable_raw_mode();
            let _ = execute!(io::stdout(), LeaveAlternateScreen, Show, ResetColor);
            previous(info);
        }));
    });
}

struct TerminalGuard {
    active: bool,
}

impl TerminalGuard {
    fn enter() -> Result<(Self, Terminal<CrosstermBackend<Stdout>>), String> {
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

    fn restore(&mut self) {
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
            Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => app.handle_key(key),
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

fn draw(frame: &mut Frame<'_>, app: &mut App<'_>) {
    let area = frame.area();
    if area.width < 52 || area.height < 14 {
        let message = Paragraph::new("Terminal too small.\nEnlarge the window (minimum 52x14).")
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Install resources "),
            )
            .wrap(Wrap { trim: true });
        frame.render_widget(message, area);
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(1),
            Constraint::Min(5),
            Constraint::Length(3),
        ])
        .split(area);

    draw_header(frame, chunks[0], app);
    draw_tabs(frame, chunks[1], app);
    draw_list(frame, chunks[2], app);
    draw_footer(frame, chunks[3], app);

    if let Mode::Conflict { entry, paths, .. } = &app.mode {
        draw_conflict_modal(frame, area, app, entry, paths, app.conflict_choice);
    }
}

fn draw_header(frame: &mut Frame<'_>, area: Rect, app: &App<'_>) {
    let title = Line::from(Span::styled(
        "Install skills and extensions in the project",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    ));
    let subtitle = Line::from(format!(
        "Selected: {} / {}",
        app.selection.selected_count(),
        app.entries.len()
    ));
    frame.render_widget(Paragraph::new(vec![title, subtitle]), area);
}

fn draw_tabs(frame: &mut Frame<'_>, area: Rect, app: &App<'_>) {
    if area.width == 0 {
        return;
    }
    let width = area.width as usize;
    let labels: Vec<(String, bool)> = (0..app.tab_count())
        .map(|tab| {
            let count = if tab == 0 {
                app.entries.len()
            } else {
                let category = &app.categories[tab - 1];
                app.entries
                    .iter()
                    .filter(|entry| &entry.category == category)
                    .count()
            };
            let label = format!(" {} ({}) ", app.tab_label(tab), count);
            (label, tab == app.tab_index)
        })
        .collect();

    let widths: Vec<usize> = labels
        .iter()
        .map(|(label, _)| label.chars().count())
        .collect();
    let total: usize = widths.iter().sum();
    let active = app.tab_index;
    let active_start: usize = widths[..active].iter().sum();
    let active_end = active_start + widths[active];
    let mut start = 0usize;
    if total > width {
        if active_end > width {
            start = active_end - width;
        }
        if active_start < start {
            start = active_start;
        }
    }

    let mut spans = Vec::new();
    let mut position = 0usize;
    for (index, (label, is_active)) in labels.iter().enumerate() {
        let label_width = widths[index];
        let label_start = position;
        let label_end = position + label_width;
        position = label_end;
        if label_end <= start || label_start >= start + width {
            continue;
        }
        let skip = start.saturating_sub(label_start);
        let take = (label_end - start).min(width);
        let visible: String = label.chars().skip(skip).take(take).collect();
        let style = if *is_active {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        spans.push(Span::styled(visible, style));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_list(frame: &mut Frame<'_>, area: Rect, app: &mut App<'_>) {
    let title = format!(" Resources — {} selected ", app.selection.selected_count());
    let block = Block::default().borders(Borders::ALL).title(title);

    if app.entries.is_empty() {
        let message =
            Paragraph::new("No resources configured.\nAdd entries to catalog.toml and rebuild.")
                .block(block)
                .wrap(Wrap { trim: true });
        frame.render_widget(message, area);
        return;
    }

    let visible = app.visible_indices();
    if visible.is_empty() {
        let message = Paragraph::new("No resources in this category.")
            .block(block)
            .wrap(Wrap { trim: true });
        frame.render_widget(message, area);
        return;
    }

    let inner = block.inner(area);
    let visible_rows = ((inner.height as usize) / 2).max(1);
    let cursor = app.selection.cursor();
    let cursor_pos = visible
        .iter()
        .position(|&index| index == cursor)
        .unwrap_or(0);
    let scroll = &mut app.tab_scrolls[app.tab_index];

    if cursor_pos < *scroll {
        *scroll = cursor_pos;
    } else if cursor_pos >= *scroll + visible_rows {
        *scroll = cursor_pos + 1 - visible_rows;
    }
    let max_offset = visible.len().saturating_sub(visible_rows);
    *scroll = (*scroll).min(max_offset);

    let end = (*scroll + visible_rows).min(visible.len());
    let mut items = Vec::with_capacity(end - *scroll);

    for &index in visible.iter().take(end).skip(*scroll) {
        let entry = &app.entries[index];
        let is_selected = app.selection.is_selected(index);
        let is_current = index == cursor;
        let marker = if is_current { "› " } else { "  " };
        let checkbox = if is_selected { "[x]" } else { "[ ]" };

        let checkbox_style = if is_selected {
            Style::default()
                .fg(Color::Green)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };
        let name_style = if is_current {
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
        };

        let first_line = Line::from(vec![
            Span::styled(marker, Style::default().fg(Color::Cyan)),
            Span::styled(checkbox, checkbox_style),
            Span::raw(" "),
            Span::styled(entry.name.clone(), name_style),
            Span::raw(" "),
            Span::styled(
                format!("[{}]", entry.install.label()),
                Style::default().fg(Color::Magenta),
            ),
        ]);
        let second_line = Line::from(vec![
            Span::raw("      "),
            Span::styled(
                one_line(&entry.description),
                Style::default().fg(Color::DarkGray),
            ),
        ]);

        items.push(ListItem::new(vec![first_line, second_line]));
    }

    frame.render_widget(List::new(items).block(block), area);
}

fn draw_footer(frame: &mut Frame<'_>, area: Rect, app: &App<'_>) {
    let keys =
        "↑/↓ or j/k move · Tab/←/→ switch category · Space select · ENTER install · q/Esc quit";
    let status = match &app.status {
        Some(status) => Line::from(Span::styled(
            status.clone(),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
        None => Line::from(Span::styled(
            "Choose one or more resources and press ENTER.",
            Style::default().fg(Color::DarkGray),
        )),
    };
    frame.render_widget(
        Paragraph::new(vec![Line::from(keys), status]).wrap(Wrap { trim: true }),
        area,
    );
}

fn draw_conflict_modal(
    frame: &mut Frame<'_>,
    area: Rect,
    app: &App<'_>,
    entry: &SkillEntry,
    paths: &[PathBuf],
    choice: ConflictChoice,
) {
    let desired_height = 8 + paths.len() as u16;
    let modal = centered_rect(68, desired_height.max(10), area);
    frame.render_widget(Clear, modal);

    let mut lines = vec![
        Line::from(vec![
            Span::raw("Skill \""),
            Span::styled(
                entry.name.clone(),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("\" already exists in:"),
        ]),
        Line::from(""),
    ];
    for path in paths {
        lines.push(Line::from(format!(
            "  • {}",
            app.relative_path(path).display()
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from("What do you want to do?"));

    let mut choice_spans = Vec::new();
    for (index, candidate) in ConflictChoice::ALL.iter().enumerate() {
        if index > 0 {
            choice_spans.push(Span::raw("   "));
        }
        let style = if *candidate == choice {
            Style::default()
                .fg(Color::Black)
                .bg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        choice_spans.push(Span::styled(format!(" {} ", candidate.label()), style));
    }
    lines.push(Line::from(choice_spans));
    lines.push(Line::from(Span::styled(
        "←/→ choose · ENTER confirm · S skip · O overwrite · A abort",
        Style::default().fg(Color::DarkGray),
    )));

    let modal_block = Block::default()
        .borders(Borders::ALL)
        .title(" Conflict ")
        .border_style(Style::default().fg(Color::Yellow));
    frame.render_widget(
        Paragraph::new(lines)
            .block(modal_block)
            .wrap(Wrap { trim: false }),
        modal,
    );
}

fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let width = width.min(area.width);
    let height = height.min(area.height);
    Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    }
}

fn one_line(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character == '\n' || character == '\r' {
                ' '
            } else {
                character
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn npx_entry() -> SkillEntry {
        SkillEntry {
            name: "pdf-tools".to_string(),
            description: "PDF tools".to_string(),
            category: "documents".to_string(),
            install: InstallKind::NpxSkill {
                repo: "owner/repo".to_string(),
                skill: "pdf-tools".to_string(),
            },
        }
    }

    fn entry(name: &str, category: &str) -> SkillEntry {
        SkillEntry {
            name: name.to_string(),
            description: format!("Description {name}"),
            category: category.to_string(),
            install: InstallKind::Extension {
                source: format!("npm:{name}"),
            },
        }
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn enter_without_selection_stays_and_shows_status() {
        let project = TempDir::new().unwrap();
        let entries = [npx_entry()];
        let mut app = App::new(&entries, project.path().to_path_buf());

        let action = app.handle_key(key(KeyCode::Enter));

        assert!(matches!(action, AppAction::Continue));
        assert!(app.status.as_deref().unwrap().contains("Select"));
    }

    #[test]
    fn selected_entry_without_conflict_is_planned() {
        let project = TempDir::new().unwrap();
        let entries = [npx_entry()];
        let mut app = App::new(&entries, project.path().to_path_buf());
        app.handle_key(key(KeyCode::Char(' ')));

        match app.handle_key(key(KeyCode::Enter)) {
            AppAction::Install(plan) => match &plan[0] {
                PlannedInstall::Run {
                    entry,
                    overwrite_paths,
                } => {
                    assert_eq!(entry.name, "pdf-tools");
                    assert!(overwrite_paths.is_empty());
                }
                other => panic!("unexpected plan: {other:?}"),
            },
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn conflict_skip_creates_skipped_plan() {
        let project = TempDir::new().unwrap();
        let target = project.path().join(".pi/skills/pdf-tools");
        fs::create_dir_all(&target).unwrap();
        let entries = [npx_entry()];
        let mut app = App::new(&entries, project.path().to_path_buf());
        app.handle_key(key(KeyCode::Char(' ')));

        assert!(matches!(
            app.handle_key(key(KeyCode::Enter)),
            AppAction::Continue
        ));
        assert!(matches!(app.mode, Mode::Conflict { .. }));

        match app.handle_key(key(KeyCode::Char('s'))) {
            AppAction::Install(plan) => {
                assert!(matches!(plan[0], PlannedInstall::Skip { .. }));
            }
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn conflict_overwrite_keeps_paths() {
        let project = TempDir::new().unwrap();
        let pi_target = project.path().join(".pi/skills/pdf-tools");
        let agents_target = project.path().join(".agents/skills/pdf-tools");
        fs::create_dir_all(&pi_target).unwrap();
        fs::create_dir_all(&agents_target).unwrap();
        let entries = [npx_entry()];
        let mut app = App::new(&entries, project.path().to_path_buf());
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Enter));

        match app.handle_key(key(KeyCode::Char('o'))) {
            AppAction::Install(plan) => match &plan[0] {
                PlannedInstall::Run {
                    overwrite_paths, ..
                } => {
                    assert!(overwrite_paths.contains(&pi_target));
                    assert!(overwrite_paths.contains(&agents_target));
                }
                other => panic!("unexpected plan: {other:?}"),
            },
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn conflict_abort_returns_to_selection_and_keeps_it() {
        let project = TempDir::new().unwrap();
        fs::create_dir_all(project.path().join(".pi/skills/pdf-tools")).unwrap();
        let entries = [npx_entry()];
        let mut app = App::new(&entries, project.path().to_path_buf());
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Enter));

        assert!(matches!(
            app.handle_key(key(KeyCode::Char('a'))),
            AppAction::Continue
        ));
        assert!(matches!(app.mode, Mode::Select));
        assert_eq!(app.selection.selected_count(), 1);
        assert!(app.pending_plan.is_empty());
    }

    #[test]
    fn categories_follow_first_appearance_order() {
        let entries = [entry("a", "beta"), entry("b", "alpha"), entry("c", "beta")];
        let project = TempDir::new().unwrap();
        let app = App::new(&entries, project.path().to_path_buf());
        assert_eq!(app.categories, vec!["beta", "alpha"]);
        assert_eq!(app.tab_count(), 3);
        assert_eq!(app.tab_label(0), "All");
        assert_eq!(app.tab_label(1), "beta");
        assert_eq!(app.tab_label(2), "alpha");
    }

    #[test]
    fn tab_keys_cycle_and_filter_entries() {
        let entries = [entry("a", "beta"), entry("b", "alpha"), entry("c", "beta")];
        let project = TempDir::new().unwrap();
        let mut app = App::new(&entries, project.path().to_path_buf());

        app.handle_key(key(KeyCode::Tab));
        assert_eq!(app.tab_index, 1);
        assert_eq!(app.visible_indices(), vec![0, 2]);
        assert_eq!(app.selection.cursor(), 0);

        app.handle_key(key(KeyCode::Right));
        assert_eq!(app.tab_index, 2);
        assert_eq!(app.visible_indices(), vec![1]);
        assert_eq!(app.selection.cursor(), 1);

        app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        assert_eq!(app.tab_index, 1);
        app.handle_key(key(KeyCode::Left));
        assert_eq!(app.tab_index, 0);
        assert_eq!(app.visible_indices(), vec![0, 1, 2]);
    }

    #[test]
    fn movement_stays_within_active_category() {
        let entries = [entry("a", "beta"), entry("b", "alpha"), entry("c", "beta")];
        let project = TempDir::new().unwrap();
        let mut app = App::new(&entries, project.path().to_path_buf());
        app.handle_key(key(KeyCode::Tab));

        app.handle_key(key(KeyCode::Down));
        assert_eq!(app.selection.cursor(), 2);
        app.handle_key(key(KeyCode::Down));
        assert_eq!(app.selection.cursor(), 2);
        app.handle_key(key(KeyCode::Up));
        assert_eq!(app.selection.cursor(), 0);
    }

    #[test]
    fn selection_and_cursor_survive_tab_switches() {
        let entries = [entry("a", "beta"), entry("b", "alpha"), entry("c", "beta")];
        let project = TempDir::new().unwrap();
        let mut app = App::new(&entries, project.path().to_path_buf());
        app.handle_key(key(KeyCode::Tab));
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Down));
        app.handle_key(key(KeyCode::Char(' ')));
        assert_eq!(app.selection.selected_indices(), vec![0, 2]);

        app.handle_key(key(KeyCode::Right));
        app.handle_key(key(KeyCode::Left));
        assert_eq!(app.tab_index, 1);
        assert_eq!(app.selection.cursor(), 2);
        assert_eq!(app.selection.selected_indices(), vec![0, 2]);

        match app.handle_key(key(KeyCode::Enter)) {
            AppAction::Install(plan) => {
                let names: Vec<_> = plan
                    .iter()
                    .map(|item| match item {
                        PlannedInstall::Run { entry, .. } => entry.name.as_str(),
                        PlannedInstall::Skip { entry, .. } => entry.name.as_str(),
                    })
                    .collect();
                assert_eq!(names, vec!["a", "c"]);
            }
            other => panic!("unexpected action: {other:?}"),
        }
    }

    #[test]
    fn arrow_navigation_changes_conflict_choice() {
        let project = TempDir::new().unwrap();
        fs::create_dir_all(project.path().join(".pi/skills/pdf-tools")).unwrap();
        let entries = [npx_entry()];
        let mut app = App::new(&entries, project.path().to_path_buf());
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Enter));

        assert_eq!(app.conflict_choice, ConflictChoice::Skip);
        app.handle_key(key(KeyCode::Right));
        assert_eq!(app.conflict_choice, ConflictChoice::Overwrite);
        app.handle_key(key(KeyCode::Left));
        assert_eq!(app.conflict_choice, ConflictChoice::Skip);
    }
}
