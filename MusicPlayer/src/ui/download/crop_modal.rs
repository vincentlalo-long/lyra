use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout},
    style::Style,
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
    Frame,
};
use crate::app::App;

/// Interactive crop editor with a live WYSIWYG result preview: every
/// frame move re-crops the source to the 1:1 window at the focal point
/// (same math as the final `center_crop`, so what you see is what the
/// download embeds). Real pixels via kitty, halfblock fallback otherwise.
pub fn render_crop_modal(frame: &mut Frame, app: &mut App) {
    let screen = frame.area();
    let popup_w = 72.min(screen.width.saturating_sub(4));
    let popup_h = 26.min(screen.height.saturating_sub(2));

    let v = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length((screen.height.saturating_sub(popup_h)) / 2),
            Constraint::Length(popup_h),
            Constraint::Min(0),
        ])
        .split(screen);
    let popup_area = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length((screen.width.saturating_sub(popup_w)) / 2),
            Constraint::Length(popup_w),
            Constraint::Min(0),
        ])
        .split(v[1])[1];

    // Colored background for the popup
    let bg_lines: Vec<Line> = (0..popup_area.height as usize)
        .map(|_| Line::from(" ".repeat(popup_area.width as usize)))
        .collect();
    frame.render_widget(
        Paragraph::new(bg_lines)
            .style(Style::default().bg(app.theme.selected_bg)),
        popup_area,
    );

    let (fx, fy) = app.download.crop_cursor;
    let block = Block::default()
        .title(format!(" 󰣵 Crop Preview ({fx:.2}, {fy:.2}) "))
        .title_alignment(Alignment::Center)
        .title_bottom(Line::from(vec![Span::styled(
            " [←/→/↑/↓: Move 5% | Shift: Fine 1% | Enter: Apply | c: Center | Esc: Cancel] ",
            Style::default().fg(app.theme.faint),
        )]))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(app.theme.border_focused));
    let inner = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(6),   // Live result preview canvas
            Constraint::Length(3), // Source info + saved focus
        ])
        .split(inner);

    // Square canvas clamped strictly inside rows[0].
    let side = rows[0].width.min(rows[0].height.saturating_mul(2)).min(40);
    let canvas_h = (side / 2).min(rows[0].height);

    if side < 2 || canvas_h < 1 {
        app.kitty_cover_rect = None;
    } else if let Some(art) = &app.download.crop_preview {
        let canvas = ratatui::layout::Rect::new(
            rows[0].x + rows[0].width.saturating_sub(side) / 2,
            rows[0].y + rows[0].height.saturating_sub(canvas_h) / 2,
            side,
            canvas_h,
        );
        if crate::cover::is_kitty_supported() {
            let buf = frame.buffer_mut();
            for y in canvas.y..canvas.bottom() {
                for x in canvas.x..canvas.right() {
                    if let Some(cell) = buf.cell_mut((x, y)) {
                        cell.set_skip(true);
                    }
                }
            }
            app.kitty_cover_rect = Some(canvas);
        } else {
            let preview_lines = art.render_halfblocks(canvas.width, canvas.height);
            frame.render_widget(Paragraph::new(preview_lines).alignment(Alignment::Center), canvas);
            app.kitty_cover_rect = None;
        }
    } else {
        app.kitty_cover_rect = None;
        frame.render_widget(
            Paragraph::new("[ No Preview — image unreadable ]").alignment(Alignment::Center),
            rows[0],
        );
    }

    let mut info = vec![Line::from(vec![Span::styled(
        match app.download.crop_img_size {
            Some((w, h)) => format!(" Source: {w}x{h}px  •  1:1 result above is exactly what gets embedded "),
            None => " Source: unknown ".to_string(),
        },
        Style::default().fg(app.theme.faint),
    )])];
    if let Some((cfx, cfy)) = app.download.cover_focus {
        info.push(Line::from(vec![Span::styled(
            format!(" Saved focus: ({cfx:.2}, {cfy:.2}) — Enter overwrites "),
            Style::default().fg(app.theme.faint),
        )]));
    } else {
        info.push(Line::from(vec![Span::styled(
            " No saved focus yet — Enter applies the frame above ".to_string(),
            Style::default().fg(app.theme.faint),
        )]));
    }
    frame.render_widget(Paragraph::new(info).alignment(Alignment::Center), rows[1]);
}

#[cfg(test)]
mod tests {
    use image::DynamicImage;
    use ratatui::{backend::TestBackend, Terminal};
    use crate::app::App;
    use crate::cover::AlbumArt;

    #[test]
    fn test_crop_modal_safe_on_tiny_terminal() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            app.download.show_crop_modal = true;
            app.download.crop_preview = Some(AlbumArt::from_dynamic_image(
                DynamicImage::new_rgba8(400, 200),
            ));

            let mut term = Terminal::new(TestBackend::new(24, 10)).unwrap();
            term.draw(|f| super::render_crop_modal(f, &mut app)).unwrap();

            // On 12x6, canvas must clamp inside rows[0] (y=2..4, x=3..9) and never overwrite/skip the bottom border
            let mut tiny = Terminal::new(TestBackend::new(12, 6)).unwrap();
            tiny.draw(|f| super::render_crop_modal(f, &mut app)).unwrap();
            let buf = tiny.backend().buffer();
            // popup_w = 8, popup_h = 4 -> centered at x=2, y=1, bottom border at y=4
            assert_ne!(
                buf[(4, 4)].symbol(),
                "▀",
                "crop preview must not draw halfblocks over the popup border"
            );
            assert!(
                !buf[(4, 4)].skip,
                "crop preview must not mark popup border cells as skip"
            );
            if let Some(r) = app.kitty_cover_rect {
                assert!(
                    r.x >= 3 && r.y >= 2 && r.right() <= 9 && r.bottom() <= 4,
                    "12x6 preview rect must stay inside inner rows[0] (3..9, 2..4), got {r:?}"
                );
            }

            // Micro terminal (8x4 -> inner height 0) must skip preview and not panic
            let mut micro = Terminal::new(TestBackend::new(8, 4)).unwrap();
            micro.draw(|f| super::render_crop_modal(f, &mut app)).unwrap();
            assert!(app.kitty_cover_rect.is_none());
        }
    }
}
