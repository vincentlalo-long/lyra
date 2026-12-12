use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, List, ListItem, ListState, Paragraph},
    Frame,
};
use crate::app::App;

/// Centered genre picker: `j/k` move, `Enter` queues the whole genre,
/// `f` filters the Playlist view, `Esc` closes.
pub fn render(frame: &mut Frame, app: &mut App) {
    let Some(picker) = &app.genre_picker else {
        return;
    };

    let screen_area = frame.area();
    let total_rows = picker.genres.len() + 1;
    let rows = total_rows.min(16) as u16;
    let popup_height = (rows + 6).min(screen_area.height).max(9);
    let popup_width = 66.min(screen_area.width.saturating_sub(2));

    let vertical_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length((screen_area.height.saturating_sub(popup_height)) / 2),
            Constraint::Length(popup_height),
            Constraint::Min(0),
        ])
        .split(screen_area);

    let popup_area = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length((screen_area.width.saturating_sub(popup_width)) / 2),
            Constraint::Length(popup_width),
            Constraint::Min(0),
        ])
        .split(vertical_chunks[1])[1];

    let mut items = Vec::new();
    for (pos, (genre, count)) in picker.genres.iter().enumerate() {
        let is_selected = pos == picker.selected;
        let is_checked = picker.is_selected(genre);
        let check_sym = if is_checked { "󰄲" } else { "󰄱" };
        let prefix = if is_selected { "▶" } else { " " };

        let style = if is_selected {
            Style::default()
                .fg(app.theme.warning)
                .bg(app.theme.selected_bg)
                .add_modifier(Modifier::BOLD)
        } else if is_checked {
            Style::default().fg(app.theme.success).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(app.theme.text)
        };

        let line = Line::from(vec![
            Span::styled(format!("{prefix} {check_sym} "), style),
            Span::styled(format!("{genre} "), style),
            Span::styled(format!("({count})"), Style::default().fg(app.theme.faint)),
        ]);
        items.push(ListItem::new(line));
    }

    // Apply Filter action row at the bottom of the list
    let is_apply_selected = picker.is_apply_button_selected();
    let apply_prefix = if is_apply_selected { "▶ " } else { "  " };
    let apply_style = if is_apply_selected {
        Style::default()
            .fg(app.theme.success)
            .bg(app.theme.selected_bg)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(app.theme.info).add_modifier(Modifier::BOLD)
    };
    items.push(ListItem::new(Line::from(vec![
        Span::styled(format!("{apply_prefix}󰄲 [ Apply Filter (f) ]"), apply_style),
    ])));

    let n_checked = picker.selected_set.len();
    let title_extra = if n_checked > 0 {
        format!(" Genres ({n_checked} selected) ")
    } else {
        " Genres (Multiple Choice) ".to_string()
    };

    let block = Block::default()
        .title(title_extra)
        .title_alignment(Alignment::Center)
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(app.theme.border_focused).add_modifier(Modifier::BOLD));

    // Colored background for the popup
    let bg_lines: Vec<Line> = (0..popup_area.height as usize)
        .map(|_| Line::from(" ".repeat(popup_area.width as usize)))
        .collect();
    frame.render_widget(
        Paragraph::new(bg_lines)
            .style(Style::default().bg(app.theme.selected_bg)),
        popup_area,
    );
    let inner = block.inner(popup_area);
    frame.render_widget(&block, popup_area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(2)])
        .split(inner);

    let mut list_state = ListState::default().with_selected(Some(picker.selected));
    frame.render_stateful_widget(List::new(items), chunks[0], &mut list_state);
    frame.render_widget(
        Paragraph::new(Line::from(vec![Span::styled(
            " Enter/Space: Select • f: Apply Filter • q: Enqueue • Esc: Close",
            Style::default().fg(app.theme.faint),
        )])),
        chunks[1],
    );
}

#[cfg(test)]
mod tests {
    use ratatui::{backend::TestBackend, Terminal};
    use crate::app::App;
    use crate::genre::GenrePicker;

    fn buffer_text(term: &Terminal<TestBackend>) -> String {
        let buf = term.backend().buffer();
        let area = buf.area;
        (0..area.height)
            .map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn test_genre_picker_scrolls_to_apply_button_with_25_genres() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            let genres = (1..=25)
                .map(|i| (format!("Genre{i:02}"), i))
                .collect();
            let mut picker = GenrePicker::new(genres);
            picker.selected = 25; // Apply Filter button
            app.genre_picker = Some(picker);

            let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
            term.draw(|f| super::render(f, &mut app)).unwrap();
            let text = buffer_text(&term);
            assert!(
                text.contains("Apply Filter"),
                "genre picker must scroll to Apply Filter button, got:\n{text}"
            );
            assert!(
                text.contains("Esc: Close"),
                "genre picker footer must not clip 'Esc: Close', got:\n{text}"
            );
        }
    }
}
