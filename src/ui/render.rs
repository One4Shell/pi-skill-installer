use std::path::PathBuf;

use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap};
use ratatui::Frame;

use crate::catalog::SkillEntry;

use super::app::{App, Mode};
use super::conflict::ConflictChoice;

pub(crate) fn draw(frame: &mut Frame<'_>, app: &mut App<'_>) {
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
