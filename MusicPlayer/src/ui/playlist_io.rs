use ratatui::{
    layout::{Constraint, Direction, Layout},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
    Frame,
};
use crate::app::{App, PlaylistIoMode};

pub fn render(frame: &mut Frame, app: &App) {
    let Some(modal) = &app.playlist_io_modal else {
        return;
    };
    let screen = frame.area();
    let popup_w = 60.min(screen.width.saturating_sub(4));
    let popup_h = 10.min(screen.height.saturating_sub(4));

    let v_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length((screen.height.saturating_sub(popup_h)) / 2),
            Constraint::Length(popup_h),
            Constraint::Min(0),
        ])
        .split(screen);

    let h_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length((screen.width.saturating_sub(popup_w)) / 2),
            Constraint::Length(popup_w),
            Constraint::Min(0),
        ])
        .split(v_chunks[1]);

    let popup_area = h_chunks[1];
    let title = match modal.mode {
        PlaylistIoMode::Import => "  Import Playlist (M3U)  ",
        PlaylistIoMode::Export => "  Export Playlist (M3U)  ",
    };
    let block = Block::default()
        .title(title)
        .title_bottom(Line::from(vec![
            Span::styled(" [Tab: Mode | Enter: Confirm | Esc: Cancel] ", Style::default().fg(app.theme.faint)),
        ]))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(app.theme.border_focused));

    // Colored background for the popup
    let bg_lines: Vec<Line> = (0..popup_area.height as usize)
        .map(|_| Line::from(" ".repeat(popup_area.width as usize)))
        .collect();
    frame.render_widget(
        Paragraph::new(bg_lines)
            .style(Style::default().bg(app.theme.selected_bg)),
        popup_area,
    );

    let mode_text = match modal.mode {
        PlaylistIoMode::Import => "Read tracks from:",
        PlaylistIoMode::Export => "Write tracks to:",
    };
    let lines = vec![
        Line::from(vec![
            Span::styled(mode_text, Style::default().fg(app.theme.warning).add_modifier(Modifier::BOLD)),
        ]),
        Line::raw(""),
        Line::from(vec![
            Span::raw("  "),
            Span::styled(&modal.input, Style::default().fg(app.theme.text).bg(app.theme.selected_bg)),
            Span::styled("█", Style::default().fg(app.theme.hint)),
        ]),
        Line::raw(""),
        Line::from(vec![
            Span::styled(" Tracks in playlist: ", Style::default().fg(app.theme.faint)),
            Span::styled(app.playlist.songs.len().to_string(), Style::default().fg(app.theme.info).add_modifier(Modifier::BOLD)),
        ]),
    ];

    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .style(Style::default().bg(app.theme.selected_bg)),
        popup_area,
    );
}

#[cfg(test)]
mod tests {
    use ratatui::{backend::TestBackend, Terminal};
    use crate::app::{App, PlaylistIoModal, PlaylistIoMode};

    #[test]
    fn test_playlist_io_modal_centered_and_safe_on_tiny_screen() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            app.playlist_io_modal = Some(PlaylistIoModal {
                mode: PlaylistIoMode::Export,
                input: "my.m3u".into(),
            });
            // On 80x24, popup_w=60 -> left border must start at col 10, not col 38
            let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
            term.draw(|f| super::render(f, &app)).unwrap();
            let buf = term.backend().buffer();
            let mut border_x = None;
            for y in 0..24 {
                for x in 0..80 {
                    if buf.cell((x, y)).map(|c| c.symbol()) == Some("╭") {
                        border_x = Some(x);
                        break;
                    }
                }
                if border_x.is_some() { break; }
            }
            assert_eq!(border_x, Some(10));

            // Tiny screen must not panic
            let mut tiny = Terminal::new(TestBackend::new(30, 12)).unwrap();
            tiny.draw(|f| super::render(f, &app)).unwrap();
        }
    }
}
