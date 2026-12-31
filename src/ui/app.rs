use std::collections::VecDeque;
use std::path::{Path, PathBuf};

use crate::catalog::{InstallKind, SkillEntry};
use crate::install::{find_conflicts, PlannedInstall};
use crate::selection::SelectionState;

use super::conflict::{ConflictChoice, PendingConflict};

/// Terminal-independent key representation consumed by the app state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Tab,
    BackTab,
    Enter,
    Esc,
    Char(char),
    CtrlC,
    Other,
}

#[derive(Debug)]
pub enum AppAction {
    Continue,
    Quit,
    Install(Vec<PlannedInstall>),
}

#[derive(Debug)]
pub(crate) enum Mode {
    Select,
    Conflict {
        slot: usize,
        entry: SkillEntry,
        paths: Vec<PathBuf>,
    },
}

pub struct App<'a> {
    pub(crate) entries: &'a [SkillEntry],
    pub(crate) categories: Vec<String>,
    pub(crate) tab_index: usize,
    pub(crate) tab_cursors: Vec<usize>,
    pub(crate) tab_scrolls: Vec<usize>,
    pub(crate) selection: SelectionState,
    pub(crate) status: Option<String>,
    pub(crate) mode: Mode,
    pub(crate) project_root: PathBuf,
    pub(crate) pending_plan: Vec<Option<PlannedInstall>>,
    pub(crate) pending_conflicts: VecDeque<PendingConflict>,
    pub(crate) conflict_choice: ConflictChoice,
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

    pub(crate) fn tab_count(&self) -> usize {
        1 + self.categories.len()
    }

    pub(crate) fn tab_label(&self, tab_index: usize) -> &str {
        if tab_index == 0 {
            "All"
        } else {
            &self.categories[tab_index - 1]
        }
    }

    pub(crate) fn visible_indices(&self) -> Vec<usize> {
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

    pub fn handle_key(&mut self, key: Key) -> AppAction {
        if key == Key::CtrlC {
            return AppAction::Quit;
        }

        match self.mode {
            Mode::Select => self.handle_select_key(key),
            Mode::Conflict { .. } => self.handle_conflict_key(key),
        }
    }

    fn handle_select_key(&mut self, key: Key) -> AppAction {
        match key {
            Key::Char('q') | Key::Esc => AppAction::Quit,
            Key::Up | Key::Char('k') => {
                self.move_cursor(-1);
                AppAction::Continue
            }
            Key::Down | Key::Char('j') => {
                self.move_cursor(1);
                AppAction::Continue
            }
            Key::Left => {
                self.switch_tab(-1);
                AppAction::Continue
            }
            Key::Right => {
                self.switch_tab(1);
                AppAction::Continue
            }
            Key::Tab => {
                self.switch_tab(1);
                AppAction::Continue
            }
            Key::BackTab => {
                self.switch_tab(-1);
                AppAction::Continue
            }
            Key::Char(' ') => {
                self.selection.toggle_current();
                self.status = None;
                AppAction::Continue
            }
            Key::Enter => self.begin_preflight(),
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

    fn handle_conflict_key(&mut self, key: Key) -> AppAction {
        if key == Key::Esc {
            return self.resolve_conflict(ConflictChoice::Abort);
        }

        match key {
            Key::Left | Key::Char('h') => {
                self.conflict_choice = self.conflict_choice.previous();
                AppAction::Continue
            }
            Key::Right | Key::Char('l') | Key::Tab => {
                self.conflict_choice = self.conflict_choice.next();
                AppAction::Continue
            }
            Key::Char('s') => self.resolve_conflict(ConflictChoice::Skip),
            Key::Char('o') | Key::Char('r') => self.resolve_conflict(ConflictChoice::Overwrite),
            Key::Char('a') => self.resolve_conflict(ConflictChoice::Abort),
            Key::Enter => self.resolve_conflict(self.conflict_choice),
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

    pub(crate) fn relative_path<'b>(&'b self, path: &'b Path) -> &'b Path {
        path.strip_prefix(&self.project_root).unwrap_or(path)
    }
}

fn finish_plan(plan: Vec<Option<PlannedInstall>>) -> Vec<PlannedInstall> {
    plan.into_iter()
        .map(|item| item.expect("preflight must fill every entry"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::InstallKind;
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

    #[test]
    fn enter_without_selection_stays_and_shows_status() {
        let project = TempDir::new().unwrap();
        let entries = [npx_entry()];
        let mut app = App::new(&entries, project.path().to_path_buf());

        let action = app.handle_key(Key::Enter);

        assert!(matches!(action, AppAction::Continue));
        assert!(app.status.as_deref().unwrap().contains("Select"));
    }

    #[test]
    fn selected_entry_without_conflict_is_planned() {
        let project = TempDir::new().unwrap();
        let entries = [npx_entry()];
        let mut app = App::new(&entries, project.path().to_path_buf());
        app.handle_key(Key::Char(' '));

        match app.handle_key(Key::Enter) {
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
        app.handle_key(Key::Char(' '));

        assert!(matches!(app.handle_key(Key::Enter), AppAction::Continue));
        assert!(matches!(app.mode, Mode::Conflict { .. }));

        match app.handle_key(Key::Char('s')) {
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
        app.handle_key(Key::Char(' '));
        app.handle_key(Key::Enter);

        match app.handle_key(Key::Char('o')) {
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
        app.handle_key(Key::Char(' '));
        app.handle_key(Key::Enter);

        assert!(matches!(
            app.handle_key(Key::Char('a')),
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

        app.handle_key(Key::Tab);
        assert_eq!(app.tab_index, 1);
        assert_eq!(app.visible_indices(), vec![0, 2]);
        assert_eq!(app.selection.cursor(), 0);

        app.handle_key(Key::Right);
        assert_eq!(app.tab_index, 2);
        assert_eq!(app.visible_indices(), vec![1]);
        assert_eq!(app.selection.cursor(), 1);

        app.handle_key(Key::BackTab);
        assert_eq!(app.tab_index, 1);
        app.handle_key(Key::Left);
        assert_eq!(app.tab_index, 0);
        assert_eq!(app.visible_indices(), vec![0, 1, 2]);
    }

    #[test]
    fn movement_stays_within_active_category() {
        let entries = [entry("a", "beta"), entry("b", "alpha"), entry("c", "beta")];
        let project = TempDir::new().unwrap();
        let mut app = App::new(&entries, project.path().to_path_buf());
        app.handle_key(Key::Tab);

        app.handle_key(Key::Down);
        assert_eq!(app.selection.cursor(), 2);
        app.handle_key(Key::Down);
        assert_eq!(app.selection.cursor(), 2);
        app.handle_key(Key::Up);
        assert_eq!(app.selection.cursor(), 0);
    }

    #[test]
    fn selection_and_cursor_survive_tab_switches() {
        let entries = [entry("a", "beta"), entry("b", "alpha"), entry("c", "beta")];
        let project = TempDir::new().unwrap();
        let mut app = App::new(&entries, project.path().to_path_buf());
        app.handle_key(Key::Tab);
        app.handle_key(Key::Char(' '));
        app.handle_key(Key::Down);
        app.handle_key(Key::Char(' '));
        assert_eq!(app.selection.selected_indices(), vec![0, 2]);

        app.handle_key(Key::Right);
        app.handle_key(Key::Left);
        assert_eq!(app.tab_index, 1);
        assert_eq!(app.selection.cursor(), 2);
        assert_eq!(app.selection.selected_indices(), vec![0, 2]);

        match app.handle_key(Key::Enter) {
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
        app.handle_key(Key::Char(' '));
        app.handle_key(Key::Enter);

        assert_eq!(app.conflict_choice, ConflictChoice::Skip);
        app.handle_key(Key::Right);
        assert_eq!(app.conflict_choice, ConflictChoice::Overwrite);
        app.handle_key(Key::Left);
        assert_eq!(app.conflict_choice, ConflictChoice::Skip);
    }
}
