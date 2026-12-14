use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::app::App;
use crate::browser::BrowserActionModal;

#[test]
fn test_browser_create_album() {
    let temp_dir = std::env::temp_dir().join("lyra_test_create_album");
    let _ = std::fs::remove_dir_all(&temp_dir);
    let _ = std::fs::create_dir_all(&temp_dir);

    if let Ok(mut app) = App::new(&temp_dir) {
        app.browser.current_dir = temp_dir.clone();
        app.browser.refresh();

        app.browser_create_album_prompt();
        assert!(matches!(
            app.browser_modal,
            Some(BrowserActionModal::NewAlbum { .. })
        ));

        // Type "Summer 2026"
        for c in "Summer 2026".chars() {
            app.handle_browser_modal_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        // Press Enter
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));

        assert!(app.browser_modal.is_none());
        assert!(temp_dir.join("Summer 2026").is_dir());
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_browser_modal_caret_edits_mid_text() {
    let temp_dir = std::env::temp_dir().join("lyra_test_modal_caret");
    let _ = std::fs::remove_dir_all(&temp_dir);
    let _ = std::fs::create_dir_all(&temp_dir);

    if let Ok(mut app) = App::new(&temp_dir) {
        app.browser.current_dir = temp_dir.clone();
        app.browser.refresh();

        app.browser_create_album_prompt();
        for c in "abcd".chars() {
            app.handle_browser_modal_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        // Caret at end; move left twice and insert mid-text.
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        assert_eq!(app.browser_caret, 2);
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE));
        // Backspace removes the inserted char.
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        // Delete removes the char at the caret ('c').
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE));
        // Home + type at front, End + type at back.
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE));
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Char('Z'), KeyModifiers::NONE));
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Char('Y'), KeyModifiers::NONE));

        match &app.browser_modal {
            Some(BrowserActionModal::NewAlbum { input }) => {
                assert_eq!(input, "ZabdY");
            }
            other => panic!("expected NewAlbum modal, got {other:?}"),
        }
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(temp_dir.join("ZabdY").is_dir());
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_browser_delete_empty_album_and_protect_non_empty() {
    let temp_dir = std::env::temp_dir().join("lyra_test_delete_album");
    let _ = std::fs::remove_dir_all(&temp_dir);
    let _ = std::fs::create_dir_all(&temp_dir);

    let empty_album = temp_dir.join("EmptyAlbum");
    let non_empty_album = temp_dir.join("NonEmptyAlbum");
    let _ = std::fs::create_dir_all(&empty_album);
    let _ = std::fs::create_dir_all(&non_empty_album);
    let _ = std::fs::write(non_empty_album.join("song.mp3"), b"audio data");

    if let Ok(mut app) = App::new(&temp_dir) {
        app.browser.current_dir = temp_dir.clone();
        app.browser.refresh();

        // Select EmptyAlbum
        if let Some(pos) = app.browser.entries.iter().position(|p| p == &empty_album) {
            app.browser.selected = pos;
            app.browser_delete_selected();
            assert!(!empty_album.exists());
        }

        // Select NonEmptyAlbum
        app.browser.refresh();
        if let Some(pos) = app
            .browser
            .entries
            .iter()
            .position(|p| p == &non_empty_album)
        {
            app.browser.selected = pos;
            app.browser_delete_selected();
            // Must NOT be deleted!
            assert!(non_empty_album.exists());
            assert!(non_empty_album.join("song.mp3").exists());
        }
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_browser_move_track_and_update_id3() {
    let temp_dir = std::env::temp_dir().join("lyra_test_move_track");
    let _ = std::fs::remove_dir_all(&temp_dir);
    let _ = std::fs::create_dir_all(&temp_dir);

    let source_file = temp_dir.join("track1.mp3");
    let target_album = temp_dir.join("TargetAlbum");
    let _ = std::fs::create_dir_all(&target_album);
    let _ = std::fs::write(&source_file, b"test audio content");

    if let Ok(mut app) = App::new(&temp_dir) {
        app.browser.current_dir = temp_dir.clone();
        app.browser.refresh();

        app.execute_move_track(source_file.clone(), &target_album, "TargetAlbum");

        assert!(!source_file.exists());
        assert!(target_album.join("track1.mp3").exists());
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_browser_set_current_as_music_folder() {
    let temp_dir = std::env::temp_dir().join("lyra_test_set_lib");
    let sub_album = temp_dir.join("MyNewAlbum");
    let _ = std::fs::create_dir_all(&sub_album);
    let song = sub_album.join("test.mp3");
    let _ = std::fs::write(&song, b"mp3");

    if let Ok(mut app) = App::new(&temp_dir) {
        app.browser.current_dir = sub_album.clone();
        app.browser_set_current_as_music_folder();

        assert_eq!(app.music_folder, sub_album);
        assert_eq!(app.playlist.songs.len(), 1);
        assert_eq!(app.playlist.songs[0], song);
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_embed_track_cover_replaces_old_apic_and_invalidates_kitty() {
    use id3::TagLike;
    let dir = std::env::temp_dir().join(format!("lyra_cover_rep_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let mp3 = dir.join("song.mp3");
    let _ = std::fs::write(&mp3, b"");
    let img1 = dir.join("old.png");
    let img2 = dir.join("new.png");
    image::RgbImage::from_pixel(8, 8, image::Rgb([10, 20, 30]))
        .save(&img1)
        .unwrap();
    image::RgbImage::from_pixel(8, 8, image::Rgb([200, 10, 10]))
        .save(&img2)
        .unwrap();

    // Seed an unrelated APIC frame (different picture_type/description) to verify full removal.
    let mut seed = id3::Tag::new();
    seed.add_frame(id3::frame::Picture {
        mime_type: "image/jpeg".to_string(),
        picture_type: id3::frame::PictureType::Other,
        description: "legacy".to_string(),
        data: vec![1, 2, 3],
    });
    seed.write_to_path(&mp3, id3::Version::Id3v24).unwrap();

    if let Ok(mut app) = App::new(&dir) {
        app.current_playing_path = Some(mp3.clone());
        app.embed_track_cover(&mp3, &img1);
        app.last_kitty_rendered = Some((Some(mp3.clone()), ratatui::layout::Rect::new(0, 0, 10, 10)));
        app.embed_track_cover(&mp3, &img2);

        let tag = id3::Tag::read_from_path(&mp3).unwrap();
        let pics: Vec<_> = tag.pictures().collect();
        assert_eq!(pics.len(), 1, "old APIC frame must be removed");
        assert_eq!(pics[0].data, std::fs::read(&img2).unwrap());
        assert!(
            app.last_kitty_rendered.is_none(),
            "Kitty cache must invalidate on cover update"
        );
        assert!(
            !dir.join("cover.jpg").exists(),
            "must not dump raw PNG bytes into cover.jpg"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_set_cover_left_arrow_goes_parent() {
    let base = std::env::temp_dir().join(format!("lyra_setcov_left_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let sub = base.join("sub");
    let _ = std::fs::create_dir_all(&sub);
    let mp3 = sub.join("song.mp3");
    let _ = std::fs::write(&mp3, b"");

    if let Ok(mut app) = App::new(&sub) {
        app.view_mode = crate::app::ViewMode::Browser;
        app.browser_modal = Some(BrowserActionModal::SetCover {
            target_file: mp3,
            picker: crate::browser::FileBrowser::for_images(&sub),
        });
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        match &app.browser_modal {
            Some(BrowserActionModal::SetCover { picker, .. }) => {
                assert_eq!(picker.current_dir, std::fs::canonicalize(&base).unwrap());
            }
            _ => panic!("SetCover modal must stay open"),
        }
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_edit_track_rename_blocks_traversal_overwrite_and_renames_lrc() {
    let dir = std::env::temp_dir().join(format!("lyra_edit_safe_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let mp3 = dir.join("old.mp3");
    let lrc = dir.join("old.lrc");
    let existing = dir.join("taken.mp3");
    let _ = std::fs::write(&mp3, b"audio1");
    let _ = std::fs::write(&lrc, b"[00:01.00] lyric");
    let _ = std::fs::write(&existing, b"audio2");

    if let Ok(mut app) = App::new(&dir) {
        app.view_mode = crate::app::ViewMode::Browser;
        // 1. Path traversal rejected
        app.browser_modal = Some(BrowserActionModal::EditTrack {
            target_file: mp3.clone(),
            field_idx: 3,
            title: "T".into(),
            artist: "A".into(),
            album: "Alb".into(),
            file_name: "../escape.mp3".into(),
        });
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(mp3.exists());
        assert_eq!(
            app.toast_text(),
            Some("Invalid file name (path separators not allowed)")
        );

        // 2. Overwriting existing file rejected
        app.browser_modal = Some(BrowserActionModal::EditTrack {
            target_file: mp3.clone(),
            field_idx: 3,
            title: "T".into(),
            artist: "A".into(),
            album: "Alb".into(),
            file_name: "taken.mp3".into(),
        });
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(mp3.exists());
        assert_eq!(std::fs::read(&existing).unwrap(), b"audio2");
        assert_eq!(app.toast_text(), Some("Target file already exists"));

        // 3. Valid Vietnamese rename also moves .lrc
        app.browser_modal = Some(BrowserActionModal::EditTrack {
            target_file: mp3.clone(),
            field_idx: 3,
            title: "Lạc Trôi".into(),
            artist: "Sơn Tùng".into(),
            album: "Single".into(),
            file_name: "Sơn Tùng - Lạc Trôi".into(),
        });
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(dir.join("Sơn Tùng - Lạc Trôi.mp3").exists());
        assert!(dir.join("Sơn Tùng - Lạc Trôi.lrc").exists());
        assert!(!lrc.exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_edit_track_rename_without_lrc_succeeds_and_rejects_backslash() {
    let dir = std::env::temp_dir().join(format!("lyra_edit_nolrc_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let mp3 = dir.join("plain.mp3");
    let _ = std::fs::write(&mp3, b"audio_plain");

    if let Ok(mut app) = App::new(&dir) {
        app.view_mode = crate::app::ViewMode::Browser;

        // Backslash separator rejected
        app.browser_modal = Some(BrowserActionModal::EditTrack {
            target_file: mp3.clone(),
            field_idx: 3,
            title: "T".into(),
            artist: "A".into(),
            album: "Alb".into(),
            file_name: "sub\\name.mp3".into(),
        });
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(mp3.exists());

        // Valid rename without companion .lrc succeeds cleanly
        app.browser_modal = Some(BrowserActionModal::EditTrack {
            target_file: mp3.clone(),
            field_idx: 3,
            title: "Renamed".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            file_name: "renamed_plain".into(),
        });
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(dir.join("renamed_plain.mp3").exists());
        assert!(!mp3.exists());
        assert!(!dir.join("renamed_plain.lrc").exists());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_edit_track_allows_ellipses_and_rejects_dot_and_dotdot() {
    let dir = std::env::temp_dir().join(format!("lyra_edit_dots_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let mp3 = dir.join("orig.mp3");
    let _ = std::fs::write(&mp3, b"audio");

    if let Ok(mut app) = App::new(&dir) {
        app.view_mode = crate::app::ViewMode::Browser;

        // ".." and "." and "../escape.mp3" must all be rejected
        for bad in ["../escape.mp3", "..", "."] {
            app.browser_modal = Some(BrowserActionModal::EditTrack {
                target_file: mp3.clone(),
                field_idx: 3,
                title: "T".into(),
                artist: "A".into(),
                album: "Alb".into(),
                file_name: bad.into(),
            });
            app.handle_browser_modal_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
            assert!(mp3.exists(), "must not rename for bad input '{bad}'");
            assert_eq!(
                app.toast_text(),
                Some("Invalid file name (path separators not allowed)"),
                "expected invalid filename toast for '{bad}'"
            );
        }

        // Valid filename containing ellipses ("Wait...mp3") must succeed
        app.browser_modal = Some(BrowserActionModal::EditTrack {
            target_file: mp3.clone(),
            field_idx: 3,
            title: "Wait...".into(),
            artist: "A".into(),
            album: "Alb".into(),
            file_name: "Wait...mp3".into(),
        });
        app.handle_browser_modal_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(dir.join("Wait...mp3").exists());
        assert!(!mp3.exists());
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_browser_prompts_resolve_unfiltered_index_under_search_filter() {
    let dir = std::env::temp_dir().join(format!("lyra_filter_prompts_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    let a = dir.join("Alpha.mp3");
    let b = dir.join("Beta.mp3");
    let z = dir.join("Zebra.mp3");
    for f in [&a, &b, &z] {
        let _ = std::fs::write(f, b"mp3");
    }

    if let Ok(mut app) = App::new(&dir) {
        app.view_mode = crate::app::ViewMode::Browser;
        app.browser.current_dir = std::fs::canonicalize(&dir).unwrap();
        app.browser.refresh();

        let canon_z = std::fs::canonicalize(&z).unwrap();
        let z_idx = app.browser.entries.iter().position(|p| p == &canon_z).unwrap();
        assert!(z_idx >= 2, "Zebra.mp3 unfiltered index should exceed filtered.len()");

        app.search_query = "zebra".into();
        let filtered = app.browser.filtered_indices(&app.search_query);
        assert_eq!(filtered.len(), 1);
        app.browser.selected = z_idx;

        app.browser_edit_prompt();
        match &app.browser_modal {
            Some(BrowserActionModal::EditTrack { target_file, .. }) => {
                assert_eq!(target_file, &canon_z);
            }
            other => panic!("expected EditTrack for Zebra.mp3, got {other:?}"),
        }
        app.browser_modal = None;

        app.browser_set_cover_prompt();
        match &app.browser_modal {
            Some(BrowserActionModal::SetCover { target_file, .. }) => {
                assert_eq!(target_file, &canon_z);
            }
            other => panic!("expected SetCover for Zebra.mp3, got {other:?}"),
        }
        app.browser_modal = None;

        app.browser_move_track_prompt();
        match &app.browser_modal {
            Some(BrowserActionModal::MoveTrack { target_file, .. }) => {
                assert_eq!(target_file, &canon_z);
            }
            other => panic!("expected MoveTrack for Zebra.mp3, got {other:?}"),
        }
        app.browser_modal = None;

        app.browser_delete_selected();
        assert!(!canon_z.exists(), "filtered Zebra.mp3 should be deleted");
        assert!(a.exists() && b.exists());
    }

    let _ = std::fs::remove_dir_all(&dir);
}
