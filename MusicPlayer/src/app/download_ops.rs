use std::path::PathBuf;
use crate::download::{DownloadEvent, DownloadRequest};
use crate::download::state::LyricsStatus;

use super::App;

impl App {
    pub fn start_metadata_download(&mut self) {
        if !self.download.show_metadata_form {
            return;
        }
        if self.download.is_downloading {
            self.set_toast("A download is already in progress (Esc to cancel)".to_string());
            return;
        }
        // A confirmed crop focus only takes effect through a local file
        // (remote URLs are re-fetched without focus). If the user cropped
        // and then picked another remote candidate, pin its prefetched
        // cache here so the focus is never silently dropped.
        if self.download.cover_focus.is_some() && self.download.form_custom_cover.is_none() {
            let pinned = self.download.selected_cover
                .and_then(|i| self.download.cover_candidates.get(i))
                .and_then(|c| c.cached_path.clone())
                .filter(|p| std::path::Path::new(p).is_file());
            if let Some(path) = pinned {
                self.download.form_custom_cover = Some(path);
                self.download.selected_cover = None;
                self.download.update_cover_preview();
            }
        }
        let custom_cover = if let Some(local_path) = self.download.form_custom_cover.as_ref().filter(|s| !s.is_empty()) {
            Some(local_path.clone())
        } else {
            self.download
                .selected_cover
                .and_then(|i| self.download.cover_candidates.get(i))
                .map(|c| c.cover_url.clone())
                .filter(|u| !u.is_empty())
                // Official search result cover is the default when the
                // user has not picked a studio candidate / local file.
                .or_else(|| self.download.search_cover_url.clone())
        };
        let req = DownloadRequest {
            url: self.download.form_url.clone(),
            output_dir: self.download.form_dir.clone(),
            title: self.download.form_title.clone(),
            artist: self.download.form_artist.clone(),
            album: self.download.form_album.clone(),
            genre: if self.download.form_genre.trim().is_empty() { None } else { Some(self.download.form_genre.trim().to_string()) },
            cover_mode: self.download.form_cover_mode.clone(),
            cover_source: self.download.cover_source.clone(),
            cover_focus: self.download.cover_focus,
            cover_url: custom_cover.clone(),
            custom_cover,
            no_lyrics: self.download.form_lyrics_mode == 2,
            no_auto_lyrics: self.download.form_lyrics_mode == 1,
            lyrics_lang: self.download.selected_lyric_lang(),
        };
        self.download.active_title = req.title.clone();
        self.download.active_artist = req.artist.clone();
        self.download.is_downloading = true;
        self.download.reset_progress();
        self.download.speed.clear();
        self.download.eta.clear();
        self.download.current_stage = "Preparing audio source...".into();
        self.download.last_error = None;
        self.download.last_completed = None;
        self.download.show_metadata_form = false;
        self.download.crop_staging = false;
        self.download.next_form_seq();
        let seq = self.download.next_download_seq();
        self.downloader.start_download(req, seq);
    }

    pub fn collect_existing_artists(&self) -> Vec<String> {
        let mut set = std::collections::BTreeSet::new();

        // 1. Current playlist songs
        for p in &self.playlist.songs {
            let meta = if let Some(cached) = self.meta_cache.get(p) {
                cached.clone()
            } else {
                crate::meta::song_meta(p)
            };
            let art = meta.artist.trim();
            if !art.is_empty() && !art.eq_ignore_ascii_case("unknown") {
                set.insert(art.to_string());
            }
        }

        // 2. All audio files in the music library directory (recursive scan)
        let lib_songs = crate::playlist::find_mp3s_in_dir(&self.music_folder, true);
        for p in &lib_songs {
            let meta = if let Some(cached) = self.meta_cache.get(p) {
                cached.clone()
            } else {
                crate::meta::song_meta(p)
            };
            let art = meta.artist.trim();
            if !art.is_empty() && !art.eq_ignore_ascii_case("unknown") {
                set.insert(art.to_string());
            }
        }

        // 3. Audio files in current browser directory if different from music_folder
        if self.browser.current_dir != self.music_folder {
            let browser_songs = crate::playlist::find_mp3s_in_dir(&self.browser.current_dir, true);
            for p in &browser_songs {
                let meta = if let Some(cached) = self.meta_cache.get(p) {
                    cached.clone()
                } else {
                    crate::meta::song_meta(p)
                };
                let art = meta.artist.trim();
                if !art.is_empty() && !art.eq_ignore_ascii_case("unknown") {
                    set.insert(art.to_string());
                }
            }
        }

        set.into_iter().collect()
    }

    pub fn collect_existing_albums(&self) -> Vec<String> {
        let mut set = std::collections::BTreeSet::new();

        // 1. Scanned songs in playlist
        for p in &self.playlist.songs {
            let meta = if let Some(cached) = self.meta_cache.get(p) {
                cached.clone()
            } else {
                crate::meta::song_meta(p)
            };
            let alb = meta.album.trim();
            if !alb.is_empty() && !alb.ends_with(" - Single") && !alb.eq_ignore_ascii_case("unknown") {
                set.insert(alb.to_string());
            }
        }

        // 2. Subdirectories in music_folder only if they actually contain audio files
        let ignore_dirs = [
            "download", "downloads", "output", "temp", "tmp", "dist",
            "target", "src", "bin", "tests", "plugins", "node_modules",
        ];
        if let Ok(entries) = std::fs::read_dir(&self.music_folder) {
            for entry in entries.flatten() {
                if let Ok(ft) = entry.file_type() {
                    if ft.is_dir() {
                        let name = entry.file_name().to_string_lossy().to_string();
                        if !name.starts_with('.') && !ignore_dirs.iter().any(|ig| name.eq_ignore_ascii_case(ig)) {
                            if let Ok(sub) = std::fs::read_dir(entry.path()) {
                                let has_audio = sub.flatten().any(|e| {
                                    e.path()
                                        .extension()
                                        .and_then(|ext| ext.to_str())
                                        .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "mp3" | "flac" | "m4a" | "wav" | "ogg"))
                                        .unwrap_or(false)
                                });
                                if has_audio {
                                    set.insert(name);
                                }
                            }
                        }
                    }
                }
            }
        }

        set.into_iter().collect()
    }

    pub fn collect_suggested_genres(&mut self) -> Vec<String> {
        let mut list = Vec::new();

        #[cfg(feature = "genre")]
        {
            let known = self.genre_db.all_known_genres(&self.playlist.songs);
            for (g, _) in known {
                if !list.iter().any(|existing: &String| existing.eq_ignore_ascii_case(&g)) {
                    list.push(g);
                }
            }
        }

        let defaults = [
            "Pop", "Anime", "Rock", "J-Pop", "V-Pop", "Ballad", "Lo-fi",
            "Electronic", "R&B", "Hip-Hop", "Acoustic", "Jazz",
        ];
        for d in defaults {
            if !list.iter().any(|existing: &String| existing.eq_ignore_ascii_case(d)) {
                list.push(d.to_string());
            }
        }

        list
    }

    /// Open the metadata form and kick off background studio-cover search
    /// (termusic songtag-style: user reviews metadata while candidates load).
    ///
    /// `album`/`cover_url`/`has_lyrics`/`lyric_langs`/`duration_secs` come
    /// from an official metadata source (Spotify/Deezer/iTunes + LRCLIB);
    /// direct YouTube URLs leave them empty/None.
    fn open_metadata_form(
        &mut self,
        url: String,
        title: String,
        artist: String,
        album: Option<String>,
        cover_url: Option<String>,
        has_lyrics: Option<bool>,
        lyric_langs: Vec<String>,
        duration_secs: u64,
    ) {
        self.download.existing_artists = self.collect_existing_artists();
        self.download.selected_artist_idx = None;
        self.download.existing_albums = self.collect_existing_albums();
        self.download.selected_album_idx = None;
        self.download.suggested_genres = self.collect_suggested_genres();
        self.download.selected_genre_idx = None;

        self.download.form_url = url;
        self.download.form_title = title.clone();
        self.download.form_artist = artist.clone();
        let album_value = album
            .clone()
            .filter(|a| !a.trim().is_empty())
            .unwrap_or_else(|| format!("{title} - Single"));
        self.download.form_album = album_value;
        self.download.search_cover_url = cover_url.filter(|u| !u.trim().is_empty());
        self.download.form_genre.clear();
        self.download.show_metadata_form = true;
        self.download.form_field_idx = 0;
        self.download.snap_cursor_to_end();
        self.download.form_custom_cover = None;
        self.download.show_cover_picker_modal = false;
        self.download.show_cover_file_picker = false;
        self.download.cover_picker_search = format!("{artist} {title}");
        self.download.cover_picker_selected = 0;
        self.download.cover_preview_art = None;
        self.download.cover_preview_path = None;
        self.download.cover_candidates.clear();
        self.download.selected_cover = None;
        self.download.is_cover_loading = true;
        // LRCLIB already told us whether synced lyrics exist; otherwise probe.
        self.download.lyrics_status = if has_lyrics == Some(true) {
            LyricsStatus::LrclibSynced
        } else {
            LyricsStatus::Probing
        };
        self.download.available_lyric_langs = lyric_langs;
        self.download.selected_lyric_lang_idx = 0;
        // Fresh cover state per download: a previous crop focus / staging
        // must never leak into the next form.
        self.download.cover_focus = None;
        self.download.crop_staging = false;
        self.download.show_crop_modal = false;
        self.download.crop_source_file = None;
        self.download.crop_preview = None;
        self.download.crop_img_size = None;
        self.download.file_hover_preview = None;
        self.download.file_hover_path = None;
        let form_seq = self.download.next_form_seq();
        let src = self.download.cover_source.clone();
        self.downloader.fetch_covers_query(artist.clone(), title.clone(), None, Some(src), form_seq);
        // Background lyric probe for the Lyrics-row badge (silent on failure).
        // A positive LRCLIB hit is authoritative and the download will use it,
        // so skip the (slower) combined probe in that case.
        if has_lyrics != Some(true) {
            self.downloader.probe_lyrics(
                self.download.form_url.clone(),
                artist,
                title,
                album.unwrap_or_default(),
                duration_secs,
                form_seq,
            );
        }
    }

    pub fn handle_download_enter(&mut self) {
        if !self.plugin_enabled(crate::plugin::PluginId::Download) {
            self.set_toast("Downloader plugin is disabled (enable it in [5] Plugins)".to_string());
            return;
        }
        if self.download.show_dir_picker {
            if let Some(selected_dir) = self.download.dir_picker.enter() {
                let path_str = selected_dir.to_string_lossy().to_string();
                self.download.form_dir = selected_dir;
                self.download.show_dir_picker = false;
                if let Some(item) = self.config_paths.iter_mut().find(|p| p.id == "download_dir") {
                    item.path = path_str.clone();
                }
                let _ = crate::config::Config::save_setting("download_dir", &path_str);
            }
        } else if self.download.show_metadata_form {
            if self.download.form_field_idx == 4 {
                // Save to field: open dir picker
                self.download.dir_picker = crate::browser::FileBrowser::new(&self.download.form_dir);
                self.download.show_dir_picker = true;
            } else if self.download.form_field_idx == 5 {
                // Cover field: open cover modal
                self.download.cover_picker_selected = match self.download.selected_cover {
                    Some(i) => i + 1,
                    None => if self.download.form_custom_cover.is_some() { 0 } else { 1 },
                };
                self.download.cover_picker_input_active = true;
                self.download.update_cover_preview();
                self.download.show_cover_picker_modal = true;
            } else if self.download.form_field_idx == 6 {
                self.download.form_field_idx = 7;
            } else if self.download.form_field_idx < 7 {
                // Advance to next field on Enter
                self.download.form_field_idx += 1;
            } else {
                // Field 7: Start download!
                self.start_metadata_download();
            }
        } else if self.download.is_input_active {
            let q = self.download.query.trim().to_string();
            if q.is_empty() {
                return;
            }
            if q.starts_with("http://") || q.starts_with("https://") || q.contains("youtu.be") {
                self.download.is_searching = true;
                self.download.is_input_active = false;
                let seq = self.download.next_search_seq();
                self.downloader.fetch_info(q, seq);
            } else {
                self.download.is_searching = true;
                self.download.is_input_active = false;
                let limit = self.download.search_limit;
                let source = self.download.search_source.clone();
                let seq = self.download.next_search_seq();
                self.downloader.search_with_limit(q, limit, source, seq);
            }
        } else if !self.download.search_results.is_empty() {
            let item = self.download.search_results[self.download.selected_result].clone();
            if item.needs_resolve() {
                // Official metadata result: resolve to a playable video
                // only now, so search stays fast and YouTube stays secondary.
                self.download.is_searching = true;
                self.download.last_error = None;
                let seq = self.download.next_search_seq();
                self.downloader.resolve_item(
                    item.artist.clone(),
                    item.title.clone(),
                    item.album.clone(),
                    item.duration_secs,
                    item.source.clone(),
                    item.cover_url.clone(),
                    item.year.clone(),
                    seq,
                );
            } else {
                self.open_metadata_form(
                    item.url.clone(),
                    item.title.clone(),
                    item.artist.clone(),
                    Some(item.album.clone()).filter(|a| !a.is_empty()),
                    Some(item.cover_url.clone()).filter(|u| !u.is_empty()),
                    item.has_lyrics,
                    Vec::new(),
                    item.duration_secs,
                );
            }
        }
    }

    /// Expands search results by +10 items (up to 50) and refetches.
    pub fn expand_download_search(&mut self) {
        let q = self.download.query.trim().to_string();
        if q.is_empty() || q.starts_with("http://") || q.starts_with("https://") || q.contains("youtu.be") {
            return;
        }
        let new_limit = self.download.expand_search_limit();
        self.download.is_searching = true;
        let source = self.download.search_source.clone();
        let seq = self.download.next_search_seq();
        self.downloader.search_with_limit(q.clone(), new_limit, source, seq);
        self.set_toast(format!("Expanding results for '{q}' to {new_limit}..."));
    }

    /// Cycles the result-count preset (5/10/15/25/50), persists it,
    /// and refetches the current query.
    pub fn cycle_search_limit(&mut self) {
        self.cycle_search_limit_setting(1);
        let next = self.download.search_limit;
        let q = self.download.query.trim().to_string();
        if q.is_empty() || q.starts_with("http://") || q.starts_with("https://") || q.contains("youtu.be") {
            return;
        }
        self.download.is_searching = true;
        let source = self.download.search_source.clone();
        let seq = self.download.next_search_seq();
        self.downloader.search_with_limit(q.clone(), next, source, seq);
        self.set_toast(format!("Search result limit: {next} (refetching '{q}')"));
    }

    /// Cycles the search provider (auto → spotify → musicbrainz → deezer →
    /// youtube → all), persists it, and refetches the current query.
    pub fn cycle_search_source(&mut self, dir: i32) {
        let next = self.download.cycle_search_source(dir);
        let _ = crate::config::Config::save_setting("search_source", &next);
        let label = self.download.search_source_label();
        let q = self.download.query.trim().to_string();
        if q.is_empty() || q.starts_with("http://") || q.starts_with("https://") || q.contains("youtu.be") {
            self.set_toast(format!("Search source: {label} (saved)"));
            return;
        }
        self.download.search_results.clear();
        self.download.selected_result = 0;
        self.download.is_searching = true;
        let source = self.download.search_source.clone();
        let limit = self.download.search_limit;
        let seq = self.download.next_search_seq();
        self.downloader.search_with_limit(q.clone(), limit, source, seq);
        self.set_toast(format!("Search source: {label} (refetching '{q}')"));
    }

    pub fn check_download_events(&mut self) {
        while let Ok(event) = self.downloader.receiver.try_recv() {
            self.handle_download_event(event);
        }
    }

    pub(crate) fn handle_download_event(&mut self, event: DownloadEvent) {
        match event {
            DownloadEvent::Searching => {
                self.download.is_searching = true;
                self.download.last_error = None;
            }
            DownloadEvent::SearchResults { seq, items } => {
                if seq != self.download.search_seq {
                    return;
                }
                self.download.is_searching = false;
                self.download.search_results = items;
                self.download.selected_result = 0;
                self.download.is_input_active = false;
            }
            DownloadEvent::InfoLoaded {
                seq,
                url,
                title,
                artist,
                album,
                source: _source,
                cover_url,
                has_lyrics,
                lyric_langs,
                duration_secs,
            } => {
                if seq != self.download.search_seq {
                    return;
                }
                self.download.is_searching = false;
                self.open_metadata_form(
                    url,
                    title,
                    artist,
                    album,
                    cover_url,
                    has_lyrics,
                    lyric_langs,
                    duration_secs,
                );
            }
            DownloadEvent::LyricsProbe { seq, source, has_manual, has_auto, available_langs } => {
                if seq != self.download.form_seq {
                    return;
                }
                self.download.lyrics_status = match (source.as_str(), has_manual, has_auto) {
                    ("lrclib", true, _) => LyricsStatus::LrclibSynced,
                    ("lrclib", false, true) => LyricsStatus::LrclibPlain,
                    ("youtube", true, _) => LyricsStatus::YoutubeManual,
                    ("youtube", false, true) => LyricsStatus::YoutubeAuto,
                    _ => LyricsStatus::None,
                };
                // Populate the language picker from probed subtitle langs.
                if !available_langs.is_empty() {
                    self.download.available_lyric_langs = available_langs;
                    self.download.selected_lyric_lang_idx = 0;
                }
            }
            DownloadEvent::ImageStaged { seq, path } => {
                if seq != self.download.form_seq {
                    return;
                }
                self.download.crop_staging = false;
                // The staged file becomes a local custom cover, so the
                // confirmed crop focus flows through the local path.
                self.download.form_custom_cover = Some(path);
                self.download.selected_cover = None;
                self.download.update_cover_preview();
                if !self.download.open_crop_modal() {
                    self.set_toast("Staged image unreadable, crop cancelled".to_string());
                }
            }
            DownloadEvent::ImageStageFailed { seq, message } => {
                if seq != self.download.form_seq {
                    return;
                }
                self.download.crop_staging = false;
                self.set_toast(format!("Crop staging failed: {message}"));
            }
            DownloadEvent::CoverLoading => {
                self.download.is_cover_loading = true;
            }
            DownloadEvent::CoverResults { seq, items } => {
                if seq != self.download.form_seq {
                    return;
                }
                self.download.is_cover_loading = false;
                self.download.cover_candidates = items;
                if self.download.form_custom_cover.is_none() && !self.download.cover_candidates.is_empty() {
                    self.download.selected_cover = Some(0);
                    self.download.cover_picker_selected = 1;
                }
                self.download.update_cover_preview();
            }
            DownloadEvent::Progress { seq, percent, speed, eta, stage } => {
                if seq != self.download.download_seq {
                    return;
                }
                self.download.is_downloading = true;
                self.download.set_progress(percent, speed, eta, stage);
            }
            DownloadEvent::Status { seq, stage } => {
                if seq != self.download.download_seq {
                    return;
                }
                self.download.current_stage = stage;
            }
            DownloadEvent::Completed { seq, title, artist, mp3_path, lrc_path: _, lyric_lang, cover_source } => {
                if seq != self.download.download_seq {
                    return;
                }
                self.download.is_downloading = false;
                let src = cover_source.unwrap_or_default();
                let suffix = if src.is_empty() || src == "none" {
                    String::new()
                } else {
                    format!(" [{src}]")
                };
                let lang_suffix = lyric_lang.as_deref().map_or_else(String::new, |l| format!(" [{l}]"));
                self.download.last_completed = Some(format!("{artist} - {title}{lang_suffix}{suffix}"));
                self.download.last_error = None;
                self.browser.refresh();
                let mp3_p = PathBuf::from(mp3_path);
                // Sorted insert that preserves playing/selected cursors
                // by path identity (no display/cursor jump mid-playback).
                self.playlist.insert_sorted(mp3_p.clone());
                // Auto-embed cover art into ID3 after download (if enabled).
                if self.cover_embed {
                    self.embed_cover_for_track(&mp3_p);
                }
                // Auto-download lyrics via LRCLIB after download (if enabled).
                if self.lyric_download {
                    if let Err(e) = self.download_lyrics_for_track(&mp3_p) {
                        self.set_toast(format!("Lyrics download failed: {e}"));
                    }
                }
            }
            DownloadEvent::Error { seq, message } => {
                if let Some(s) = seq {
                    if s != self.download.download_seq {
                        return;
                    }
                    self.download.is_downloading = false;
                }
                self.download.is_searching = false;
                self.download.last_error = Some(message);
            }
        }
    }

    /// Embeds cover art (cover.jpg / cover.png next to the track) into the
    /// track's ID3 APIC frame using a Python helper (mutagen). Silent on
    /// failure — cover embedding is a nice-to-have, not a blocker.
    pub fn embed_cover_for_track(&mut self, mp3_path: &PathBuf) {
        let parent = match mp3_path.parent() {
            Some(p) => p,
            None => return,
        };
        // Find cover image next to the track.
        let cover_exts = ["cover.jpg", "cover.jpeg", "cover.png", "cover.webp"];
        let cover_path = cover_exts.iter().find_map(|name| {
            let p = parent.join(name);
            if p.is_file() { Some(p) } else { None }
        });
        let Some(cover_path) = cover_path else {
            return;
        };

        let mp3_str = mp3_path.to_string_lossy().to_string();
        let cover_str = cover_path.to_string_lossy().to_string();

        // Escape backslashes and quotes for safe embedding in a Python string literal.
        let mp3_py = mp3_str.replace('\\', "\\\\").replace('"', "\\\"");
        let cover_py = cover_str.replace('\\', "\\\\").replace('"', "\\\"");

        let python_code = format!(
            "from mutagen.id3 import ID3, APIC\n\
             from mutagen.mp3 import MP3\n\
             try:\n\
                 audio = MP3(\"{mp3}\", ID3=ID3)\n\
                 try:\n\
                     tags = audio.tags\n\
                 except Exception:\n\
                     tags = ID3()\n\
                     audio.tags = tags\n\
                 tags.delall(\"APIC\")\n\
                 with open(\"{cover}\", \"rb\") as f:\n\
                     data = f.read()\n\
                 mime = \"image/png\" if \"{cover}\".lower().endswith(\".png\") else \"image/jpeg\"\n\
                 tags.add(APIC(encoding=3, mime=mime, type=3, desc=\"Cover\", data=data))\n\
                 audio.save(v2_version=3)\n\
                 print(\"OK\")\n\
             except Exception as e:\n\
                 print(f\"ERR: {{e}}\")\n",
            mp3 = mp3_py,
            cover = cover_py,
        );

        let output = std::process::Command::new("python3")
            .args(["-c", &python_code])
            .output();

        match output {
            Ok(out) => {
                let stdout = String::from_utf8_lossy(&out.stdout);
                if stdout.trim() == "OK" {
                    self.set_toast(format!("Cover embedded: {}", mp3_path.display()));
                    self.meta_cache.remove(mp3_path);
                } else {
                    self.set_toast(format!("Cover embed failed: {stdout}"));
                }
            }
            Err(e) => {
                self.set_toast(format!("Cover embed failed: python3 not available ({e})"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::download::events::CoverCandidate;

    #[test]
    fn test_collect_existing_artists_discovers_subfolder_tracks() {
        let temp_dir = std::env::temp_dir().join(format!("lyra_artist_test_{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let sub_dir = temp_dir.join("Anime Album");
        std::fs::create_dir_all(&sub_dir).unwrap();

        // Create dummy audio files with artist - title filename pattern
        let song1 = sub_dir.join("Konomi Suzuki - This game.mp3");
        let song2 = sub_dir.join("Aya Hirano - God knows.mp3");
        std::fs::write(&song1, b"dummy mp3 1").unwrap();
        std::fs::write(&song2, b"dummy mp3 2").unwrap();

        if let Ok(app) = App::new(&temp_dir) {
            let artists = app.collect_existing_artists();
            assert!(artists.contains(&"Konomi Suzuki".to_string()), "Must find Konomi Suzuki from subdirectory");
            assert!(artists.contains(&"Aya Hirano".to_string()), "Must find Aya Hirano from subdirectory");
        }

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_submit_pins_remote_candidate_when_focus_set() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            let cached = std::env::temp_dir().join("test_submit_pin.png");
            let img = image::RgbImage::new(400, 200);
            let _ = img.save(&cached);

            // Cropped earlier, then user picked another remote candidate.
            app.download.show_metadata_form = true;
            app.download.form_url = "https://example.com/watch?v=x".to_string();
            app.download.cover_focus = Some((0.2, 0.8));
            app.download.form_custom_cover = None;
            app.download.cover_candidates = vec![CoverCandidate {
                source: "web".into(),
                artist: "A".into(),
                title: "T".into(),
                album: "Alb".into(),
                year: String::new(),
                cover_url: "https://example.com/new.jpg".into(),
                score: 80.0,
                cached_path: Some(cached.to_string_lossy().to_string()),
            }];
            app.download.selected_cover = Some(0);

            app.start_metadata_download();

            // Pinned to the prefetched file so focus survives the submit.
            assert_eq!(
                app.download.form_custom_cover,
                Some(cached.to_string_lossy().to_string())
            );
            assert_eq!(app.download.selected_cover, None);

            let _ = std::fs::remove_file(&cached);
        }
    }

    #[test]
    fn test_stale_search_and_download_events_are_ignored() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            app.download.search_seq = 2;
            app.download.is_searching = true;
            // Send stale seq=1 search results via downloader test helper
            app.handle_download_event(DownloadEvent::SearchResults { seq: 1, items: vec![] });
            assert!(app.download.is_searching, "stale search event must not clear is_searching");

            // Stale cancelled download error (seq=1) must not clobber active download (seq=2)
            app.download.download_seq = 2;
            app.download.is_downloading = true;
            app.handle_download_event(DownloadEvent::Error { seq: Some(1), message: "old error".into() });
            assert!(app.download.is_downloading, "old download error must not cancel new download");
            assert!(app.download.last_error.is_none());
        }
    }

    #[test]
    fn test_image_stage_failed_clears_crop_staging_flag() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            app.download.form_seq = 3;
            app.download.crop_staging = true;
            app.handle_download_event(DownloadEvent::ImageStageFailed {
                seq: 3,
                message: "Download failed".into(),
            });
            assert!(!app.download.crop_staging);
            assert!(app.toast_text().is_some());
        }
    }

    #[test]
    fn test_start_metadata_download_blocks_concurrent_download() {
        let temp_dir = std::env::temp_dir();
        if let Ok(mut app) = App::new(&temp_dir) {
            app.download.show_metadata_form = true;
            app.download.is_downloading = true;
            app.download.active_title = "First".into();
            app.download.form_title = "Second".into();
            app.start_metadata_download();
            assert_eq!(app.download.active_title, "First");
            assert!(app.download.show_metadata_form, "form stays open when blocked");
        }
    }
}
