use ratatui::{
    layout::{Constraint, Direction, Layout},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
    Frame,
};
use crate::app::App;

pub fn render(frame: &mut Frame, app: &App) {
    let Some(modal) = &app.lyric_search_modal else {
        return;
    };
    let screen = frame.area();
    let popup_w: u16 = 60u16.min(screen.width.saturating_sub(4));
    let popup_h: u16 = ((modal.results.len() + 8).min(20).min(screen.height.saturating_sub(2) as usize)) as u16;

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

    // Colored background for the popup
    let bg_lines: Vec<Line> = (0..popup_area.height as usize)
        .map(|_| Line::from(" ".repeat(popup_area.width as usize)))
        .collect();
    frame.render_widget(
        Paragraph::new(bg_lines)
            .style(Style::default().bg(app.theme.selected_bg)),
        popup_area,
    );

    let block = Block::default()
        .title(Span::styled(
            "  Search Lyrics (LRCLIB) ",
            Style::default().fg(app.theme.accent).add_modifier(Modifier::BOLD),
        ))
        .title_bottom(Line::from(vec![
            Span::styled(" ↑/k: Up  ↓/j: Down  ", Style::default().fg(app.theme.faint)),
            Span::styled("Enter: Save  Esc: Cancel", Style::default().fg(app.theme.faint)),
        ]))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(app.theme.border_focused));

    let inner = block.inner(popup_area);

    if inner.height < 2 {
        return;
    }

    let mut lines = Vec::new();

    // Query line
    lines.push(Line::from(vec![
        Span::styled("Query: ", Style::default().fg(app.theme.warning).add_modifier(Modifier::BOLD)),
        Span::styled(&modal.query, Style::default().fg(app.theme.text)),
    ]));
    lines.push(Line::raw(""));

    if modal.is_loading {
        lines.push(Line::from(vec![
            Span::styled("Searching LRCLIB...", Style::default().fg(app.theme.muted)),
        ]));
    } else if modal.results.is_empty() {
        lines.push(Line::from(vec![
            Span::styled("No results found.", Style::default().fg(app.theme.muted)),
        ]));
    } else {
        lines.push(Line::from(vec![
            Span::styled("Results: ", Style::default().fg(app.theme.warning).add_modifier(Modifier::BOLD)),
        ]));
        lines.push(Line::raw(""));

        let max_results = (inner.height as usize).saturating_sub(6).max(1);
        let scroll = if modal.results.len() > max_results {
            modal
                .selected
                .saturating_sub(max_results - 1)
                .min(modal.results.len() - max_results)
        } else {
            0
        };

        for (i, result) in modal.results.iter().enumerate().skip(scroll).take(max_results) {
            let is_selected = i == modal.selected;
            let prefix = if is_selected {
                "▸ "
            } else {
                "  "
            };
            let prefix_style = if is_selected {
                Style::default().fg(app.theme.accent).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(app.theme.faint)
            };

            let synced_tag = if result.synced {
                " [synced]"
            } else {
                " [plain]"
            };

            let label = if result.album.is_empty() {
                format!("{} - {} ({}s){}", result.artist, result.title, result.duration, synced_tag)
            } else {
                format!("{} - {} [{}] ({}s){}", result.artist, result.title, result.album, result.duration, synced_tag)
            };

            lines.push(Line::from(vec![
                Span::styled(prefix, prefix_style),
                Span::styled(
                    label,
                    if is_selected {
                        Style::default().fg(app.theme.warning).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(app.theme.text)
                    },
                ),
            ]));
        }
    }

    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::styled("Selected song: ", Style::default().fg(app.theme.faint)),
        Span::styled(
            modal.song_path.as_ref()
                .and_then(|p| p.file_name().and_then(|n| n.to_str()))
                .unwrap_or("unknown"),
            Style::default().fg(app.theme.info).add_modifier(Modifier::BOLD),
        ),
    ]));

    let paragraph = Paragraph::new(lines)
        .block(block)
        .style(Style::default().bg(app.theme.selected_bg));
    frame.render_widget(paragraph, popup_area);
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use ratatui::{backend::TestBackend, Terminal};
    use crate::app::{App, LyricSearchModal, LyricSearchResult};

    fn buffer_text(term: &Terminal<TestBackend>) -> String {
        let buf = term.backend().buffer();
        let area = buf.area;
        (0..area.height)
            .map(|y| (0..area.width).map(|x| buf[(x, y)].symbol()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn test_lyric_search_renders_separator_and_selected_song() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            app.lyric_search_modal = Some(LyricSearchModal {
                query: "A B".into(),
                results: vec![LyricSearchResult {
                    artist: "A".into(),
                    title: "B".into(),
                    album: "C".into(),
                    duration: 180,
                    lyrics: "[00:01.00] hello".into(),
                    synced: true,
                }],
                selected: 0,
                song_path: Some(PathBuf::from("/tmp/song.mp3")),
                is_loading: false,
            });

            let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
            term.draw(|f| super::render(f, &app)).unwrap();
            let text = buffer_text(&term);
            assert!(
                text.contains("A - B"),
                "lyric search must render 'A - B', got:\n{text}"
            );
            assert!(
                text.contains("Selected song:"),
                "lyric search must render 'Selected song:', got:\n{text}"
            );
        }
    }
}
