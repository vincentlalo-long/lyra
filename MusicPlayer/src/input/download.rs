use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use crate::app::{App, ViewMode};
use crate::input::delete_last_word;

pub(super) fn handle_download_key(app: &mut App, event: KeyEvent) -> bool {
    // 0. Cover File Picker Popup (pick local image from disk)
    if app.download.show_cover_file_picker {
        match event.code {
            KeyCode::Esc => {
                app.download.show_cover_file_picker = false;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                app.download.cover_file_picker.previous("");
                app.download.refresh_file_hover();
            }
            KeyCode::Down | KeyCode::Char('j') => {
                app.download.cover_file_picker.next("");
                app.download.refresh_file_hover();
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(selected_file) = app.download.cover_file_picker.enter() {
                    app.download.form_custom_cover = Some(selected_file.to_string_lossy().to_string());
                    app.download.selected_cover = None;
                    app.download.cover_picker_selected = 0;
                    app.download.show_cover_file_picker = false;
                    app.download.show_cover_picker_modal = false;
                    app.download.update_cover_preview();
                } else {
                    // Entered a directory: refresh the hover preview.
                    app.download.refresh_file_hover();
                }
            }
            _ => {}
        }
        return true;
    }

    // 0.5 Cover Search & Live Preview Modal
    if app.download.show_cover_picker_modal {
        if app.download.cover_picker_input_active {
            let has_ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
            let has_alt = event.modifiers.contains(KeyModifiers::ALT);
            if has_alt {
                return true;
            }
            if has_ctrl {
                match event.code {
                    KeyCode::Char('u') | KeyCode::Char('U') => app.download.cover_picker_search.clear(),
                    KeyCode::Char('w') | KeyCode::Char('W') => delete_last_word(&mut app.download.cover_picker_search),
                    _ => {}
                }
                return true;
            }
            match event.code {
                KeyCode::Esc => {
                    app.download.cover_picker_input_active = false;
                }
                KeyCode::Down | KeyCode::Tab => {
                    app.download.cover_picker_input_active = false;
                }
                KeyCode::Enter => {
                    let q = app.download.cover_picker_search.trim().to_string();
                    if !q.is_empty() {
                        app.download.cover_candidates.clear();
                        app.download.selected_cover = None;
                        app.download.cover_preview_art = None;
                        app.download.cover_preview_path = None;
                        app.download.cover_picker_selected = 0;
                        app.download.is_cover_loading = true;
                        let cover_seq = app.download.next_cover_seq();
                        app.downloader.fetch_covers_query(
                            app.download.form_artist.clone(),
                            app.download.form_title.clone(),
                            Some(q),
                            Some("all".to_string()),
                            cover_seq,
                        );
                    }
                    app.download.cover_picker_input_active = false;
                }
                KeyCode::Backspace => {
                    app.download.cover_picker_search.pop();
                }
                KeyCode::Char(c) => {
                    app.download.cover_picker_search.push(c);
                }
                _ => {}
            }
            return true;
        }

        match event.code {
            KeyCode::Esc => {
                app.download.show_cover_picker_modal = false;
            }
            KeyCode::Tab | KeyCode::Char('/') => {
                app.download.cover_picker_input_active = true;
            }
            KeyCode::Char('b') | KeyCode::Char('B') => {
                app.download.cover_file_picker = crate::browser::FileBrowser::for_images(&app.download.form_dir);
                app.download.show_cover_file_picker = true;
                app.download.refresh_file_hover();
            }
            KeyCode::Char('c') | KeyCode::Char('C') | KeyCode::Delete => {
                app.download.cover_picker_selected = 0;
                app.download.form_custom_cover = None;
                app.download.selected_cover = None;
                app.download.update_cover_preview();
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if app.download.cover_picker_selected == 0 {
                    app.download.cover_picker_input_active = true;
                } else {
                    app.download.cover_picker_selected -= 1;
                    if app.download.cover_picker_selected > 0 {
                        app.download.selected_cover = Some(app.download.cover_picker_selected - 1);
                        app.download.form_custom_cover = None;
                    }
                    app.download.update_cover_preview();
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let total = 1 + app.download.cover_candidates.len();
                if total > 0 {
                    app.download.cover_picker_selected = (app.download.cover_picker_selected + 1) % total;
                    if app.download.cover_picker_selected > 0 {
                        app.download.selected_cover = Some(app.download.cover_picker_selected - 1);
                        app.download.form_custom_cover = None;
                    }
                    app.download.update_cover_preview();
                }
            }
            KeyCode::Enter => {
                if app.download.cover_picker_selected == 0 || app.download.cover_candidates.is_empty() {
                    app.download.cover_file_picker = crate::browser::FileBrowser::for_images(&app.download.form_dir);
                    app.download.show_cover_file_picker = true;
                    app.download.refresh_file_hover();
                } else {
                    app.download.selected_cover = Some(app.download.cover_picker_selected - 1);
                    app.download.form_custom_cover = None;
                    app.download.show_cover_picker_modal = false;
                }
            }
            KeyCode::Backspace => {
                app.download.cover_picker_input_active = true;
                app.download.cover_picker_search.pop();
            }
            KeyCode::Char(c) if !matches!(c, ' ' | '\t' | '\r' | '\n') => {
                app.download.cover_picker_input_active = true;
                app.download.cover_picker_search.push(c);
            }
            _ => {}
        }
        return true;
    }

    // 0.7 Crop-focus editor (live WYSIWYG result preview).
    // Arrows move the fixed 1:1 frame in 5% steps, Shift+arrows fine-tune 1%.
    if app.download.show_crop_modal {
        const STEP: f32 = 0.05;
        const FINE_STEP: f32 = 0.01;
        let step = if event.modifiers.contains(KeyModifiers::SHIFT) { FINE_STEP } else { STEP };
        let clamp01 = |v: f32| v.clamp(0.0, 1.0);
        // Moving the frame rebuilds the preview; drop the kitty cache so
        // post_render rewrites the pixels (same path, new content).
        let mut moved = false;
        match event.code {
            KeyCode::Esc => {
                app.download.show_crop_modal = false;
            }
            KeyCode::Left | KeyCode::Char('h') => {
                app.download.crop_cursor.0 = clamp01(app.download.crop_cursor.0 - step);
                moved = true;
            }
            KeyCode::Right | KeyCode::Char('l') => {
                app.download.crop_cursor.0 = clamp01(app.download.crop_cursor.0 + step);
                moved = true;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                app.download.crop_cursor.1 = clamp01(app.download.crop_cursor.1 - step);
                moved = true;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                app.download.crop_cursor.1 = clamp01(app.download.crop_cursor.1 + step);
                moved = true;
            }
            KeyCode::Char('c') | KeyCode::Char('C') => {
                app.download.cover_focus = None;
                app.download.crop_cursor = (0.5, 0.5);
                app.download.show_crop_modal = false;
                app.set_toast("Crop focus cleared (center)".to_string());
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                let (fx, fy) = app.download.crop_cursor;
                app.download.cover_focus = Some((fx, fy));
                app.download.show_crop_modal = false;
                // Focus only affects center_crop: switch the mode so the
                // choice visibly takes effect on download.
                app.download.form_cover_mode = "center_crop".to_string();
                // Pin the cropped file as the custom cover. Without this,
                // a remote candidate would be re-fetched from its URL at
                // download time and the focus silently ignored.
                if app.download.form_custom_cover.is_none() {
                    if let Some(src) = app.download.crop_source_file.clone() {
                        app.download.form_custom_cover = Some(src);
                        app.download.selected_cover = None;
                        app.download.cover_picker_selected = 0;
                        app.download.update_cover_preview();
                    }
                }
                app.set_toast(format!("Crop focus: ({fx:.2}, {fy:.2}) + mode center_crop"));
            }
            _ => {}
        }
        if moved {
            app.download.refresh_crop_preview();
            app.last_kitty_rendered = None;
        }
        return true;
    }

    // 1. Directory Picker Popup
    if app.download.show_dir_picker {
        match event.code {
            KeyCode::Esc => {
                app.download.show_dir_picker = false;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                app.download.dir_picker.previous("");
            }
            KeyCode::Down | KeyCode::Char('j') => {
                app.download.dir_picker.next("");
            }
            KeyCode::Enter => {
                app.download.dir_picker.enter();
            }
            KeyCode::Char(' ') => {
                // Select current picker folder as destination
                let path_str = app.download.dir_picker.current_dir.to_string_lossy().to_string();
                app.download.form_dir = app.download.dir_picker.current_dir.clone();
                app.download.show_dir_picker = false;
                if let Some(item) = app.config_paths.iter_mut().find(|p| p.id == "download_dir") {
                    item.path = path_str.clone();
                }
                let _ = crate::config::Config::save_setting("download_dir", &path_str);
            }
            KeyCode::Char('r') | KeyCode::Char('R') => {
                // Re-scan disk (picks up albums created in Browser with N).
                app.download.dir_picker.refresh();
                let n = app.download.dir_picker.entries.iter().filter(|p| p.is_dir()).count();
                app.set_toast(format!("Refreshed: {n} folders"));
            }
            _ => {}
        }
        return true;
    }

    // 2. Mode 2: Metadata Form Modal
    if app.download.show_metadata_form {
        let has_ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
        let has_alt = event.modifiers.contains(KeyModifiers::ALT);

        // Cancel modal via Esc or Ctrl+C
        if event.code == KeyCode::Esc || (has_ctrl && (event.code == KeyCode::Char('c') || event.code == KeyCode::Char('C'))) {
            app.download.show_metadata_form = false;
            app.download.crop_staging = false;
            app.download.next_form_seq();
            app.download.next_cover_seq();
            return true;
        }

        // Quick submit via Ctrl+Enter or Ctrl+S from any field
        if has_ctrl && (event.code == KeyCode::Enter || event.code == KeyCode::Char('s') || event.code == KeyCode::Char('S')) {
            app.start_metadata_download();
            return true;
        }

        // Quick clear current text field via Ctrl+U or Ctrl+K
        if has_ctrl && (event.code == KeyCode::Char('u') || event.code == KeyCode::Char('k')) {
            match app.download.form_field_idx {
                0 => { app.download.form_title.clear(); }
                1 => { app.download.form_artist.clear(); }
                2 => {
                    app.download.form_album.clear();
                    app.download.selected_album_idx = None;
                }
                3 => {
                    app.download.form_genre.clear();
                    app.download.selected_genre_idx = None;
                }
                _ => {}
            }
            app.download.form_cursor = 0;
            return true;
        }

        // Quick delete word before the caret via Ctrl+W or Ctrl+Backspace
        if has_ctrl && (event.code == KeyCode::Char('w') || event.code == KeyCode::Backspace) {
            match app.download.form_field_idx {
                0 => { app.download.cursor_delete_word(); }
                1 => { app.download.cursor_delete_word(); }
                2 => {
                    app.download.cursor_delete_word();
                    app.download.selected_album_idx = None;
                }
                3 => {
                    app.download.cursor_delete_word();
                    app.download.selected_genre_idx = None;
                }
                _ => {}
            }
            return true;
        }

        if has_alt {
            return true;
        }

        if has_ctrl {
            if event.code == KeyCode::Left {
                if app.download.form_field_idx == 1 {
                    cycle_artist(app, -1);
                    return true;
                } else if app.download.form_field_idx == 2 {
                    cycle_album(app, -1);
                    return true;
                } else if app.download.form_field_idx == 3 {
                    cycle_genre(app, -1);
                    return true;
                }
            } else if event.code == KeyCode::Right {
                if app.download.form_field_idx == 1 {
                    cycle_artist(app, 1);
                    return true;
                } else if app.download.form_field_idx == 2 {
                    cycle_album(app, 1);
                    return true;
                } else if app.download.form_field_idx == 3 {
                    cycle_genre(app, 1);
                    return true;
                }
            }
            return true;
        }

        match event.code {
            KeyCode::Tab => {
                let next = (app.download.form_field_idx + 1) % 8;
                app.download.move_form_field(next);
            }
            KeyCode::BackTab => {
                let prev = (app.download.form_field_idx + 7) % 8;
                app.download.move_form_field(prev);
            }
            KeyCode::Down => {
                // On the Lyrics row with available languages, Up/Down cycle
                // languages instead of moving fields.
                if app.download.form_field_idx == 6 && !app.download.available_lyric_langs.is_empty() {
                    let n = app.download.available_lyric_langs.len();
                    app.download.selected_lyric_lang_idx = (app.download.selected_lyric_lang_idx + 1) % n;
                } else {
                    let next = (app.download.form_field_idx + 1) % 8;
                    app.download.move_form_field(next);
                }
            }
            KeyCode::Up => {
                if app.download.form_field_idx == 6 && !app.download.available_lyric_langs.is_empty() {
                    let n = app.download.available_lyric_langs.len();
                    app.download.selected_lyric_lang_idx = (app.download.selected_lyric_lang_idx + n - 1) % n;
                } else {
                    let prev = (app.download.form_field_idx + 7) % 8;
                    app.download.move_form_field(prev);
                }
            }
            KeyCode::Home => {
                if app.download.form_field_idx < 4 {
                    app.download.cursor_home();
                }
            }
            KeyCode::End => {
                if app.download.form_field_idx < 4 {
                    app.download.cursor_end();
                }
            }
            KeyCode::Enter => {
                if app.download.form_field_idx == 4 {
                    app.download.dir_picker = crate::browser::FileBrowser::for_dirs(&app.download.form_dir);
                    app.download.show_dir_picker = true;
                } else if app.download.form_field_idx == 5 {
                    sync_cover_picker_selected(app);
                    app.download.cover_picker_input_active = true;
                    app.download.update_cover_preview();
                    app.download.show_cover_picker_modal = true;
                } else if app.download.form_field_idx == 6 {
                    app.download.move_form_field(7);
                } else if app.download.form_field_idx < 7 {
                    let next = app.download.form_field_idx + 1;
                    app.download.move_form_field(next);
                } else {
                    app.start_metadata_download();
                }
            }
            KeyCode::Left => {
                // Text fields: move the caret. Suggestion cycling moved to
                // Ctrl+Left (cover/lyrics rows still cycle with Left).
                if app.download.form_field_idx < 4 {
                    app.download.cursor_left();
                } else if app.download.form_field_idx == 5 {
                    cycle_cover(app, -1);
                } else if app.download.form_field_idx == 6 {
                    app.download.form_lyrics_mode = if app.download.form_lyrics_mode == 0 { 2 } else { app.download.form_lyrics_mode - 1 };
                }
            }
            KeyCode::Right => {
                if app.download.form_field_idx < 4 {
                    app.download.cursor_right();
                } else if app.download.form_field_idx == 5 {
                    cycle_cover(app, 1);
                } else if app.download.form_field_idx == 6 {
                    app.download.form_lyrics_mode = (app.download.form_lyrics_mode + 1) % 3;
                }
            }
            KeyCode::Backspace => {
                match app.download.form_field_idx {
                    0..=3 => { app.download.cursor_backspace(); }
                    _ => {}
                }
                if app.download.form_field_idx == 2 {
                    app.download.selected_album_idx = None;
                } else if app.download.form_field_idx == 3 {
                    app.download.selected_genre_idx = None;
                }
                if app.download.form_field_idx == 5 {
                    app.download.form_custom_cover = None;
                    app.download.selected_cover = None;
                    sync_cover_picker_selected(app);
                    app.download.update_cover_preview();
                }
            }
            KeyCode::Delete => {
                match app.download.form_field_idx {
                    0..=3 => { app.download.cursor_delete(); }
                    _ => {}
                }
                if app.download.form_field_idx == 2 {
                    app.download.selected_album_idx = None;
                } else if app.download.form_field_idx == 3 {
                    app.download.selected_genre_idx = None;
                }
                if app.download.form_field_idx == 5 {
                    app.download.form_custom_cover = None;
                    app.download.selected_cover = None;
                    sync_cover_picker_selected(app);
                    app.download.update_cover_preview();
                }
            }
            KeyCode::Char(' ') => {
                if app.download.form_field_idx == 4 {
                    app.download.dir_picker = crate::browser::FileBrowser::for_dirs(&app.download.form_dir);
                    app.download.show_dir_picker = true;
                } else if app.download.form_field_idx == 5 {
                    cycle_cover(app, 1);
                } else if app.download.form_field_idx == 6 {
                    app.download.form_lyrics_mode = (app.download.form_lyrics_mode + 1) % 3;
                } else if app.download.form_field_idx == 7 {
                    app.start_metadata_download();
                } else {
                    match app.download.form_field_idx {
                        0..=3 => { app.download.cursor_insert(' '); }
                        _ => {}
                    }
                    if app.download.form_field_idx == 2 {
                        app.download.selected_album_idx = None;
                    } else if app.download.form_field_idx == 3 {
                        app.download.selected_genre_idx = None;
                    }
                }
            }
            KeyCode::Char(c) => {
                if app.download.form_field_idx == 5 && (c == 'p' || c == 'P' || c == 'v' || c == 'V') {
                    sync_cover_picker_selected(app);
                    app.download.cover_picker_input_active = true;
                    app.download.update_cover_preview();
                    app.download.show_cover_picker_modal = true;
                } else if app.download.form_field_idx == 5 && (c == 'b' || c == 'B') {
                    app.download.cover_file_picker = crate::browser::FileBrowser::for_images(&app.download.form_dir);
                    app.download.show_cover_file_picker = true;
                    app.download.refresh_file_hover();
                } else if app.download.form_field_idx == 5 && (c == 'm' || c == 'M') {
                    // Cycle cover processing mode; local files and studio
                    // covers go through the same mode (no more blur-only).
                    cycle_cover_mode(app);
                } else if app.download.form_field_idx == 5 && (c == 's' || c == 'S') {
                    // Cycle cover search source (auto/all/web/itunes/youtube).
                    cycle_cover_source(app);
                } else if app.download.form_field_idx == 5 && (c == 'r' || c == 'R') {
                    // Interactive crop: move the fixed 1:1 frame over the
                    // source image and pick the focal point. Remote images
                    // already prefetched to disk crop directly; otherwise
                    // the image is staged on demand in the background.
                    if app.download.crop_staging {
                        app.set_toast("Staging image for crop editor...".to_string());
                    } else if !app.download.open_crop_modal() {
                        let fallback_url = app.download.selected_cover
                            .and_then(|i| app.download.cover_candidates.get(i))
                            .map(|c| c.cover_url.clone())
                            .filter(|u| !u.is_empty());
                        match fallback_url {
                            Some(url) => {
                                app.download.crop_staging = true;
                                app.downloader.stage_image_for_crop(url, app.download.form_seq);
                                app.set_toast("Downloading image for crop editor...".to_string());
                            }
                            None => {
                                app.set_toast("Pick a cover image first (local file or candidate)".to_string());
                            }
                        }
                    }
                } else {
                    match app.download.form_field_idx {
                        0..=1 => { app.download.cursor_insert(c); }
                        2 => {
                            app.download.cursor_insert(c);
                            app.download.selected_album_idx = None;
                        }
                        3 => {
                            // Typing ',' at end-of-text auto-formats the
                            // separator; mid-text it inserts plainly.
                            let at_end = {
                                let len = app.download.form_genre.chars().count();
                                app.download.form_cursor >= len
                            };
                            if c == ',' && at_end {
                                let trimmed = app.download.form_genre.trim_end();
                                if !trimmed.is_empty() && !trimmed.ends_with(',') && !trimmed.ends_with(';') && !trimmed.ends_with('/') {
                                    app.download.form_genre = format!("{trimmed}, ");
                                } else {
                                    app.download.cursor_insert(',');
                                }
                                app.download.snap_cursor_to_end();
                            } else {
                                app.download.cursor_insert(c);
                            }
                            app.download.selected_genre_idx = None;
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        return true;
    }

    // 2.5 Active download cancellation via Esc or Ctrl+C
    if app.download.is_downloading {
        if event.code == KeyCode::Esc || (event.modifiers.contains(KeyModifiers::CONTROL) && event.code == KeyCode::Char('c')) {
            app.downloader.cancel();
            app.download.next_download_seq();
            app.download.is_downloading = false;
            app.download.last_error = Some("Download cancelled by user.".to_string());
            return true;
        }
    }

    // 3. Main Download View: Query input active
    if app.download.is_input_active {
        let has_ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
        let has_alt = event.modifiers.contains(KeyModifiers::ALT);

        if has_ctrl {
            match event.code {
                KeyCode::Char('u') | KeyCode::Char('U') => {
                    app.download.query.clear();
                }
                KeyCode::Char('w') | KeyCode::Char('W') => {
                    delete_last_word(&mut app.download.query);
                }
                KeyCode::Char('c') | KeyCode::Char('C') => {
                    app.download.is_input_active = false;
                }
                // Cycle the search provider without leaving the input.
                KeyCode::Char('s') | KeyCode::Char('S') => {
                    app.cycle_search_source(1);
                }
                _ => {}
            }
            return true;
        }

        if has_alt {
            return true;
        }

        match event.code {
            KeyCode::F(2) => {
                app.cycle_search_source(1);
            }
            KeyCode::Tab => {
                app.download.is_input_active = false;
                app.toggle_view();
            }
            KeyCode::Esc => {
                app.download.is_input_active = false;
                app.download.last_error = None;
                app.download.last_completed = None;
            }
            KeyCode::Enter => {
                app.on_enter();
            }
            KeyCode::Backspace => {
                app.download.query.pop();
            }
            KeyCode::Down => {
                if !app.download.search_results.is_empty() {
                    app.download.is_input_active = false;
                }
            }
            KeyCode::Char(c) => {
                app.download.query.push(c);
            }
            _ => {}
        }
        return true;
    }

    // 4. Navigating search results & Normal Mode
    let has_ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
    let has_alt = event.modifiers.contains(KeyModifiers::ALT);

    if has_ctrl && (event.code == KeyCode::Char('c') || event.code == KeyCode::Char('C')) {
        return false;
    }

    if has_ctrl || has_alt {
        return true;
    }

    match event.code {
        KeyCode::Tab => {
            app.toggle_view();
            return true;
        }
        KeyCode::Esc => {
            app.download.last_error = None;
            app.download.last_completed = None;
            return true;
        }
        KeyCode::Char('/') | KeyCode::Char('i') => {
            app.download.is_input_active = true;
            return true;
        }
        KeyCode::Up | KeyCode::Char('k') => {
            if app.download.selected_result == 0 {
                app.download.is_input_active = true;
            } else {
                app.download.selected_result -= 1;
            }
            return true;
        }
        KeyCode::Down | KeyCode::Char('j') => {
            if !app.download.search_results.is_empty() {
                app.download.selected_result = (app.download.selected_result + 1) % app.download.search_results.len();
            }
            return true;
        }
        KeyCode::Enter => {
            if app.download.search_results.is_empty() {
                app.download.is_input_active = true;
            } else {
                app.on_enter();
            }
            return true;
        }
        KeyCode::Char('e') => {
            app.expand_download_search();
            return true;
        }
        KeyCode::Char('E') => {
            app.cycle_search_limit();
            return true;
        }
        KeyCode::Char('s') | KeyCode::Char('S') => {
            app.cycle_search_source(1);
            return true;
        }
        KeyCode::Char('1') => { app.view_mode = ViewMode::Playlist; return true; }
        KeyCode::Char('2') => { app.view_mode = ViewMode::Queue; return true; }
        KeyCode::Char('3') => { app.view_mode = ViewMode::Browser; return true; }
        KeyCode::Char('4') => { app.view_mode = ViewMode::Extensions; return true; }
        KeyCode::Char('5') => { app.view_mode = ViewMode::Plugins; return true; }
        KeyCode::Char('q') | KeyCode::Char('Q') => return false,
        KeyCode::Char('?') => { app.show_help = true; app.help_scroll = 0; return true; }
        KeyCode::Char(' ') => { app.audio.toggle_pause(); return true; }
        KeyCode::Char('n') | KeyCode::Char('N') => { app.play_next_track(); return true; }
        KeyCode::Char('p') | KeyCode::Char('P') => { app.play_prev_track(); return true; }
        KeyCode::Left | KeyCode::Char('h') => { app.audio.seek_backward(5); return true; }
        KeyCode::Right | KeyCode::Char('l') => { app.audio.seek_forward(5); return true; }
        KeyCode::Char('+') | KeyCode::Char('=') => { app.audio.volume_up(); return true; }
        KeyCode::Char('-') | KeyCode::Char('_') => { app.audio.volume_down(); return true; }
        KeyCode::Char('m') | KeyCode::Char('M') => { app.audio.toggle_mute(); return true; }
        _ => {}
    }

    true
}

fn sync_cover_picker_selected(app: &mut App) {
    app.download.cover_picker_selected =
        if app.download.form_custom_cover.is_some() || app.download.cover_candidates.is_empty() {
            0
        } else {
            match app.download.selected_cover {
                Some(i) => i + 1,
                None => 1,
            }
        };
}

fn cycle_cover(app: &mut App, dir: i32) {
    app.download.form_custom_cover = None;
    let n = app.download.cover_candidates.len();
    if n == 0 {
        return;
    }
    // States: None (Auto best) -> 0 -> 1 ... -> n-1 -> None.
    let total = n as i32 + 1;
    let cur = match app.download.selected_cover {
        None => 0,
        Some(i) => i as i32 + 1,
    };
    let next = (cur + dir).rem_euclid(total);
    app.download.selected_cover = if next == 0 { None } else { Some(next as usize - 1) };
    app.download.cover_picker_selected = match app.download.selected_cover {
        Some(i) => i + 1,
        None => 1,
    };
    app.download.update_cover_preview();
}

/// Cycles the cover processing mode sent as `--cover-mode`:
/// auto -> itunes -> blur_pad -> center_crop -> auto.
/// Studio search only runs for auto/itunes; the other modes reuse the
/// YouTube thumbnail (see Python `LyraPipeline`).
fn cycle_cover_mode(app: &mut App) {
    const MODES: [&str; 4] = ["auto", "itunes", "blur_pad", "center_crop"];
    let cur = MODES.iter().position(|m| *m == app.download.form_cover_mode).unwrap_or(0);
    let next = MODES[(cur + 1) % MODES.len()];
    app.download.form_cover_mode = next.to_string();
    app.set_toast(format!("Cover mode: {next}"));
}

/// Cycles the studio provider set for cover search (`auto` = music
/// platforms, `all` = +web, `web` = generic web results, …).
/// Refetches candidates immediately with the new source.
fn cycle_cover_source(app: &mut App) {
    const SOURCES: [&str; 5] = ["auto", "all", "web", "itunes", "youtube"];
    let cur = SOURCES.iter().position(|s| *s == app.download.cover_source).unwrap_or(0);
    let next = SOURCES[(cur + 1) % SOURCES.len()];
    app.download.cover_source = next.to_string();
    app.download.cover_candidates.clear();
    app.download.selected_cover = None;
    app.download.cover_picker_selected = 0;
    let cover_seq = app.download.next_cover_seq();
    if next == "youtube" {
        app.download.is_cover_loading = false;
        app.download.update_cover_preview();
        app.set_toast("Cover source: youtube (thumbnail fallback)".to_string());
        return;
    }
    app.download.is_cover_loading = true;
    let artist = app.download.form_artist.clone();
    let title = app.download.form_title.clone();
    app.downloader.fetch_covers_query(artist, title, None, Some(next.to_string()), cover_seq);
    app.set_toast(format!("Cover source: {next} (searching...)"));
}

fn cycle_artist(app: &mut App, dir: i32) {
    let n = app.download.existing_artists.len();
    if n == 0 {
        return;
    }
    let total = n as i32;
    let next = match app.download.selected_artist_idx {
        None => if dir > 0 { 0 } else { (total - 1) as usize },
        Some(i) => (i as i32 + dir).rem_euclid(total) as usize,
    };
    app.download.selected_artist_idx = Some(next);
    if let Some(art) = app.download.existing_artists.get(next) {
        app.download.form_artist = art.clone();
    }
    app.download.snap_cursor_to_end();
}

fn cycle_album(app: &mut App, dir: i32) {
    let n = app.download.existing_albums.len();
    if n == 0 {
        return;
    }
    let total = n as i32;
    let next = match app.download.selected_album_idx {
        None => if dir > 0 { 0 } else { (total - 1) as usize },
        Some(i) => (i as i32 + dir).rem_euclid(total) as usize,
    };
    app.download.selected_album_idx = Some(next);
    if let Some(alb) = app.download.existing_albums.get(next) {
        app.download.form_album = alb.clone();
    }
    app.download.snap_cursor_to_end();
}

fn cycle_genre(app: &mut App, dir: i32) {
    if app.download.suggested_genres.is_empty() {
        return;
    }

    let text = &app.download.form_genre;
    let last_delim_idx = text.rfind([',', ';', '/']);

    let (prefix, current_token) = match last_delim_idx {
        Some(idx) => {
            let p = &text[..=idx];
            let tok = text[idx + 1..].trim();
            (p.to_string(), tok.to_string())
        }
        None => ("".to_string(), text.trim().to_string()),
    };

    let already_chosen: Vec<String> = prefix
        .split([',', ';', '/'])
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();

    let candidates: Vec<&String> = app
        .download
        .suggested_genres
        .iter()
        .filter(|g| !already_chosen.contains(&g.to_lowercase()))
        .collect();

    if candidates.is_empty() {
        return;
    }

    let total = candidates.len() as i32;
    let current_idx_in_cand = if !current_token.is_empty() {
        candidates.iter().position(|g| g.eq_ignore_ascii_case(&current_token))
    } else {
        None
    };

    let next_idx = match current_idx_in_cand {
        Some(i) => (i as i32 + dir).rem_euclid(total) as usize,
        None => match app.download.selected_genre_idx {
            Some(i) => (i as i32 + dir).rem_euclid(total) as usize,
            None => if dir > 0 { 0 } else { (total - 1) as usize },
        },
    };

    app.download.selected_genre_idx = Some(next_idx);
    let chosen = candidates[next_idx];

    if prefix.is_empty() {
        app.download.form_genre = chosen.clone();
    } else {
        let clean_prefix = prefix.trim_end();
        if clean_prefix.ends_with(',') || clean_prefix.ends_with(';') || clean_prefix.ends_with('/') {
            app.download.form_genre = format!("{clean_prefix} {chosen}");
        } else {
            app.download.form_genre = format!("{clean_prefix}, {chosen}");
        }
    }
    app.download.snap_cursor_to_end();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_delete_last_word() {
        let mut s = "Hello World Album".to_string();
        delete_last_word(&mut s);
        assert_eq!(s, "Hello World");
        delete_last_word(&mut s);
        assert_eq!(s, "Hello");
        delete_last_word(&mut s);
        assert_eq!(s, "");
    }

    #[test]
    fn test_download_mode_tab_switching_and_esc() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            app.view_mode = ViewMode::Extensions;
            assert!(!app.download.is_input_active);

            // In normal mode, pressing '1' switches to Playlist view
            let key_1 = KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE);
            handle_download_key(&mut app, key_1);
            assert_eq!(app.view_mode, ViewMode::Playlist);

            // Switch back to Extensions view
            app.view_mode = ViewMode::Extensions;
            assert!(!app.download.is_input_active);

            // Press '/' to focus search input
            let key_slash = KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE);
            handle_download_key(&mut app, key_slash);
            assert!(app.download.is_input_active);

            // Type some query
            let key_a = KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE);
            handle_download_key(&mut app, key_a);
            assert_eq!(app.download.query, "a");

            // Press Esc to unfocus search input
            let key_esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
            handle_download_key(&mut app, key_esc);
            assert!(!app.download.is_input_active);

            // Now pressing '5' switches to Plugins view
            let key_5 = KeyEvent::new(KeyCode::Char('5'), KeyModifiers::NONE);
            handle_download_key(&mut app, key_5);
            assert_eq!(app.view_mode, ViewMode::Plugins);
        }
    }

    #[test]
    fn test_crop_editor_key_flow_sets_focus() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            let wide = std::env::temp_dir().join("test_crop_keys.png");
            let img = image::RgbImage::new(400, 200);
            let _ = img.save(&wide);

            app.download.show_metadata_form = true;
            app.download.form_field_idx = 5; // Cover row
            app.download.form_custom_cover = Some(wide.to_string_lossy().to_string());

            // `r` opens the crop editor.
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
            assert!(app.download.show_crop_modal);

            // Move frame right + down, then confirm.
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

            assert!(!app.download.show_crop_modal);
            let (fx, fy) = app.download.cover_focus.expect("focus must be set");
            assert!((fx - 0.55).abs() < 1e-6);
            assert!((fy - 0.55).abs() < 1e-6);
            assert_eq!(app.download.form_cover_mode, "center_crop");

            let _ = std::fs::remove_file(&wide);
        }
    }

    #[test]
    fn test_crop_confirm_pins_remote_candidate_as_local() {
        use crate::download::events::CoverCandidate;
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            let wide = std::env::temp_dir().join("test_crop_remote.png");
            let img = image::RgbImage::new(400, 200);
            let _ = img.save(&wide);

            app.download.show_metadata_form = true;
            app.download.form_field_idx = 5; // Cover row
            // Remote candidate with a prefetched disk cache, no local pick.
            app.download.cover_candidates = vec![CoverCandidate {
                source: "itunes".into(),
                artist: "A".into(),
                title: "T".into(),
                album: "Alb".into(),
                year: String::new(),
                cover_url: "https://example.com/cover.jpg".into(),
                score: 90.0,
                cached_path: Some(wide.to_string_lossy().to_string()),
            }];
            app.download.selected_cover = Some(0);
            assert!(app.download.form_custom_cover.is_none());

            handle_download_key(&mut app, KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE));
            assert!(app.download.show_crop_modal);
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

            // The cached file must be pinned as custom cover, otherwise the
            // final download re-fetches the URL and silently drops focus.
            assert_eq!(
                app.download.form_custom_cover,
                Some(wide.to_string_lossy().to_string())
            );
            assert_eq!(app.download.selected_cover, None);
            assert!(app.download.cover_focus.is_some());

            let _ = std::fs::remove_file(&wide);
        }
    }

    #[test]
    fn test_cycle_album_and_genre() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            app.download.show_metadata_form = true;
            app.download.form_field_idx = 2; // Album field
            app.download.existing_albums = vec!["Album A".to_string(), "Album B".to_string()];
            app.download.form_album = "Old Album".to_string();
            app.download.snap_cursor_to_end();

            // Plain arrows move the caret now (text untouched)...
            let _key_right = KeyEvent::new(KeyCode::Right, KeyModifiers::NONE);
            let key_left = KeyEvent::new(KeyCode::Left, KeyModifiers::NONE);
            handle_download_key(&mut app, key_left);
            assert_eq!(app.download.form_album, "Old Album");
            assert_eq!(app.download.selected_album_idx, None);

            // ...while Ctrl+arrows cycle suggestions.
            let key_ctrl_right = KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL);
            handle_download_key(&mut app, key_ctrl_right);
            assert_eq!(app.download.form_album, "Album A");
            assert_eq!(app.download.selected_album_idx, Some(0));

            // Ctrl+Right cycles to Album B
            handle_download_key(&mut app, key_ctrl_right);
            assert_eq!(app.download.form_album, "Album B");
            assert_eq!(app.download.selected_album_idx, Some(1));

            // Ctrl+Right wraps back to Album A
            handle_download_key(&mut app, key_ctrl_right);
            assert_eq!(app.download.form_album, "Album A");
            assert_eq!(app.download.selected_album_idx, Some(0));

            // Typing a char inserts at the caret and resets selected_album_idx
            let key_char = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
            handle_download_key(&mut app, key_char);
            assert_eq!(app.download.form_album, "Album Ax");
            assert_eq!(app.download.selected_album_idx, None);

            // Now test Genre field (idx 3)
            app.download.move_form_field(3);
            app.download.suggested_genres = vec!["Pop".to_string(), "Rock".to_string()];
            app.download.form_genre = String::new();
            app.download.snap_cursor_to_end();

            // Ctrl+Left cycles backwards to Rock (last item)
            let key_ctrl_left = KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL);
            handle_download_key(&mut app, key_ctrl_left);
            assert_eq!(app.download.form_genre, "Rock");
            assert_eq!(app.download.selected_genre_idx, Some(1));

            // Ctrl+Left cycles backwards to Pop
            handle_download_key(&mut app, key_ctrl_left);
            assert_eq!(app.download.form_genre, "Pop");
            assert_eq!(app.download.selected_genre_idx, Some(0));

            // Type comma to add a second genre
            let key_comma = KeyEvent::new(KeyCode::Char(','), KeyModifiers::NONE);
            handle_download_key(&mut app, key_comma);
            assert_eq!(app.download.form_genre, "Pop, ");

            // Ctrl+Right cycles the next genre without overwriting Pop
            handle_download_key(&mut app, key_ctrl_right);
            assert_eq!(app.download.form_genre, "Pop, Rock");

            // Now test Artist field (idx 1)
            app.download.move_form_field(1);
            app.download.existing_artists = vec!["Artist 1".to_string(), "Artist 2".to_string()];
            app.download.form_artist = "Old Artist".to_string();
            app.download.snap_cursor_to_end();

            // Ctrl+Right cycles to Artist 1
            handle_download_key(&mut app, key_ctrl_right);
            assert_eq!(app.download.form_artist, "Artist 1");
            assert_eq!(app.download.selected_artist_idx, Some(0));

            // Ctrl+Right cycles to Artist 2
            handle_download_key(&mut app, key_ctrl_right);
            assert_eq!(app.download.form_artist, "Artist 2");
            assert_eq!(app.download.selected_artist_idx, Some(1));

            // Ctrl+Left cycles back to Artist 1
            handle_download_key(&mut app, key_ctrl_left);
            assert_eq!(app.download.form_artist, "Artist 1");
            assert_eq!(app.download.selected_artist_idx, Some(0));
        }
    }

    #[test]
    fn test_form_caret_insert_and_delete_mid_text() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            app.download.show_metadata_form = true;
            app.download.move_form_field(0);
            app.download.form_title = "Hello World".to_string();
            app.download.snap_cursor_to_end();

            let key_left = KeyEvent::new(KeyCode::Left, KeyModifiers::NONE);
            let key_right = KeyEvent::new(KeyCode::Right, KeyModifiers::NONE);
            let key_home = KeyEvent::new(KeyCode::Home, KeyModifiers::NONE);
            // Move caret left 5 times -> between "Hello " and "World".
            for _ in 0..5 {
                handle_download_key(&mut app, key_left);
            }
            assert_eq!(app.download.form_cursor, 6);

            // Insert mid-text.
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE));
            assert_eq!(app.download.form_title, "Hello XWorld");
            assert_eq!(app.download.form_cursor, 7);

            // Backspace removes the inserted char.
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
            assert_eq!(app.download.form_title, "Hello World");
            assert_eq!(app.download.form_cursor, 6);

            // Delete removes the char at the caret.
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE));
            assert_eq!(app.download.form_title, "Hello orld");

            // Right at end clamps; Home goes to 0.
            handle_download_key(&mut app, key_right);
            handle_download_key(&mut app, key_home);
            assert_eq!(app.download.form_cursor, 0);

            // Backspace at 0 is a no-op.
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
            assert_eq!(app.download.form_title, "Hello orld");

            // Ctrl+W deletes the word before the caret.
            app.download.move_form_field(0);
            app.download.form_title = "Hello brave World".to_string();
            app.download.snap_cursor_to_end();
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
            assert_eq!(app.download.form_title, "Hello brave ");
        }
    }

    #[test]
    fn test_lyrics_row_tab_and_backtab_exit_field_6_with_langs() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            app.download.show_metadata_form = true;
            app.download.form_field_idx = 6;
            app.download.available_lyric_langs = vec!["vi".into(), "en".into(), "ja".into()];
            app.download.selected_lyric_lang_idx = 0;

            // Up wraps from 0 -> 2 (last lang)
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
            assert_eq!(app.download.form_field_idx, 6);
            assert_eq!(app.download.selected_lyric_lang_idx, 2);

            // Tab MUST leave field 6 -> 7
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
            assert_eq!(app.download.form_field_idx, 7);

            // BackTab from 6 MUST go to 5
            app.download.form_field_idx = 6;
            handle_download_key(&mut app, KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
            assert_eq!(app.download.form_field_idx, 5);
        }
    }

    #[test]
    fn test_cycle_cover_and_local_pick_update_preview_path() {
        use crate::download::events::CoverCandidate;
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            let p1 = temp_dir.join("lyra_prev_1.png");
            let p2 = temp_dir.join("lyra_prev_2.png");
            let p_local = temp_dir.join("lyra_prev_local.png");
            for p in [&p1, &p2, &p_local] {
                image::RgbImage::new(10, 10).save(p).unwrap();
            }

            app.download.show_metadata_form = true;
            app.download.form_field_idx = 5;
            app.download.cover_candidates = vec![
                CoverCandidate { source: "itunes".into(), artist: "A".into(), title: "T".into(), album: "Alb1".into(), year: String::new(), cover_url: "https://x/1".into(), score: 90.0, cached_path: Some(p1.to_string_lossy().into()) },
                CoverCandidate { source: "deezer".into(), artist: "A".into(), title: "T".into(), album: "Alb2".into(), year: String::new(), cover_url: "https://x/2".into(), score: 85.0, cached_path: Some(p2.to_string_lossy().into()) },
            ];
            app.download.selected_cover = Some(0);
            app.download.cover_picker_selected = 1;
            app.download.update_cover_preview();
            assert_eq!(app.download.cover_preview_path.as_deref(), Some(p1.to_string_lossy().as_ref()));

            // Right arrow on field 5 must switch preview to candidate 2
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
            assert_eq!(app.download.selected_cover, Some(1));
            assert_eq!(app.download.cover_preview_path.as_deref(), Some(p2.to_string_lossy().as_ref()));

            // Setting form_custom_cover must immediately switch preview to local file
            app.download.form_custom_cover = Some(p_local.to_string_lossy().into());
            app.download.selected_cover = None;
            app.download.update_cover_preview();
            assert_eq!(app.download.cover_preview_path.as_deref(), Some(p_local.to_string_lossy().as_ref()));

            for p in [&p1, &p2, &p_local] { let _ = std::fs::remove_file(p); }
        }
    }

    #[test]
    fn test_cycle_cover_source_youtube_does_not_stay_loading() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            app.download.show_metadata_form = true;
            app.download.form_field_idx = 5;
            app.download.cover_source = "itunes".into();
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE));
            assert_eq!(app.download.cover_source, "youtube");
            assert!(!app.download.is_cover_loading);
        }
    }

    #[test]
    fn test_metadata_form_esc_and_ctrl_c_reset_crop_staging_and_bump_form_seq() {
        use crate::download::events::DownloadEvent;
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            let staged_img = temp_dir.join(format!("lyra_staged_cancel_{}.png", std::process::id()));
            image::RgbImage::new(20, 20).save(&staged_img).unwrap();

            for cancel_key in [
                KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL),
            ] {
                app.download.show_metadata_form = true;
                app.download.show_crop_modal = false;
                app.download.crop_staging = true;
                app.download.form_custom_cover = None;
                let old_seq = app.download.form_seq;

                handle_download_key(&mut app, cancel_key);
                assert!(!app.download.show_metadata_form);
                assert!(!app.download.crop_staging);
                assert_ne!(app.download.form_seq, old_seq);

                // Late ImageStaged carrying the pre-cancel form_seq must be ignored.
                app.handle_download_event(DownloadEvent::ImageStaged {
                    seq: old_seq,
                    path: staged_img.to_string_lossy().to_string(),
                });
                assert!(!app.download.show_crop_modal);
                assert!(app.download.form_custom_cover.is_none());
            }

            let _ = std::fs::remove_file(&staged_img);
        }
    }

    #[test]
    fn test_cover_picker_empty_candidates_enter_opens_local_file_picker() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            app.download.show_metadata_form = true;
            app.download.form_field_idx = 5;
            app.download.cover_candidates.clear();
            app.download.form_custom_cover = None;
            app.download.selected_cover = None;

            // Open cover picker modal via Enter on field 5
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            assert!(app.download.show_cover_picker_modal);
            assert_eq!(app.download.cover_picker_selected, 0);

            // Leave search bar with Tab, then press Enter -> opens local file picker
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
            assert!(!app.download.cover_picker_input_active);
            handle_download_key(&mut app, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            assert!(app.download.show_cover_file_picker);
            assert_eq!(app.download.selected_cover, None);
        }
    }

    #[test]
    fn test_cover_picker_clear_key_resets_selection_and_clears_preview() {
        use crate::download::events::CoverCandidate;
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            let p1 = temp_dir.join(format!("lyra_clr_1_{}.png", std::process::id()));
            let p2 = temp_dir.join(format!("lyra_clr_2_{}.png", std::process::id()));
            image::RgbImage::new(10, 10).save(&p1).unwrap();
            image::RgbImage::new(10, 10).save(&p2).unwrap();

            app.download.show_metadata_form = true;
            app.download.show_cover_picker_modal = true;
            app.download.cover_picker_input_active = false;
            app.download.cover_candidates = vec![
                CoverCandidate { source: "itunes".into(), artist: "A".into(), title: "T".into(), album: "Alb1".into(), year: String::new(), cover_url: "https://x/1".into(), score: 90.0, cached_path: Some(p1.to_string_lossy().into()) },
                CoverCandidate { source: "deezer".into(), artist: "A".into(), title: "T".into(), album: "Alb2".into(), year: String::new(), cover_url: "https://x/2".into(), score: 85.0, cached_path: Some(p2.to_string_lossy().into()) },
            ];
            app.download.cover_picker_selected = 2;
            app.download.selected_cover = Some(1);
            app.download.update_cover_preview();
            assert!(app.download.cover_preview_path.is_some());

            handle_download_key(&mut app, KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
            assert_eq!(app.download.cover_picker_selected, 0);
            assert!(app.download.selected_cover.is_none());
            assert!(app.download.form_custom_cover.is_none());
            assert!(app.download.cover_preview_path.is_none());
            assert!(app.download.cover_preview_art.is_none());

            let _ = std::fs::remove_file(&p1);
            let _ = std::fs::remove_file(&p2);
        }
    }
}
