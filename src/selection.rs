#[derive(Debug, Clone)]
pub struct SelectionState {
    cursor: usize,
    selected: Vec<bool>,
}

impl SelectionState {
    pub fn new(len: usize) -> Self {
        Self {
            cursor: 0,
            selected: vec![false; len],
        }
    }

    pub fn len(&self) -> usize {
        self.selected.len()
    }

    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn set_cursor(&mut self, index: usize) {
        if !self.is_empty() {
            self.cursor = index.min(self.len() - 1);
        }
    }

    pub fn toggle_current(&mut self) {
        if let Some(value) = self.selected.get_mut(self.cursor) {
            *value = !*value;
        }
    }

    pub fn is_selected(&self, index: usize) -> bool {
        self.selected.get(index).copied().unwrap_or(false)
    }

    pub fn selected_count(&self) -> usize {
        self.selected.iter().filter(|value| **value).count()
    }

    pub fn selected_indices(&self) -> Vec<usize> {
        self.selected
            .iter()
            .enumerate()
            .filter_map(|(index, value)| value.then_some(index))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_selection_ignores_toggle() {
        let mut state = SelectionState::new(0);
        state.toggle_current();
        assert_eq!(state.cursor(), 0);
        assert_eq!(state.selected_count(), 0);
    }

    #[test]
    fn toggle_and_indices_follow_cursor() {
        let mut state = SelectionState::new(4);
        state.set_cursor(1);
        state.toggle_current();
        state.set_cursor(3);
        state.toggle_current();
        assert!(state.is_selected(1));
        assert!(state.is_selected(3));
        assert!(!state.is_selected(0));
        assert_eq!(state.selected_count(), 2);
        assert_eq!(state.selected_indices(), vec![1, 3]);

        state.set_cursor(1);
        state.toggle_current();
        assert_eq!(state.selected_indices(), vec![3]);
    }

    #[test]
    fn set_cursor_clamps_and_ignores_empty() {
        let mut empty = SelectionState::new(0);
        empty.set_cursor(5);
        assert_eq!(empty.cursor(), 0);

        let mut state = SelectionState::new(3);
        state.set_cursor(2);
        assert_eq!(state.cursor(), 2);
        state.set_cursor(99);
        assert_eq!(state.cursor(), 2);
    }
}
