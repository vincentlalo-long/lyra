use std::{path::PathBuf, time::Instant};

use super::events::{CoverCandidate, SearchItem};

/// Source-aware lyric availability shown next to the Lyrics field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricsStatus {
    /// Probe in flight.
    Probing,
    /// LRCLIB has synchronized lyrics (used first by the download pipeline).
    LrclibSynced,
    /// LRCLIB only has plain text (no .lrc can be written).
    LrclibPlain,
    /// No LRCLIB synced lyrics; YouTube manual captions are the fallback.
    YoutubeManual,
    /// No LRCLIB synced lyrics; only YouTube auto captions are available.
    YoutubeAuto,
    /// No lyrics found.
    None,
}

impl Default for LyricsStatus {
    fn default() -> Self {
        Self::Probing
    }
}

pub struct DownloadState {
    pub query: String,
    pub is_input_active: bool,
    pub is_searching: bool,
    pub search_results: Vec<SearchItem>,
    pub selected_result: usize,
    pub result_list_state: ratatui::widgets::ListState,
    pub search_limit: usize,
    /// Search provider policy: auto/spotify/musicbrainz/deezer/itunes/youtube/all.
    /// `auto` prefers official music APIs and only falls back to YouTube.
    pub search_source: String,
    /// Official cover art attached to the opened (resolved) result.
    /// Used as the download cover when the user has not picked one.
    pub search_cover_url: Option<String>,

    // Mode 2: Metadata Review / Edit Form
    pub show_metadata_form: bool,
    pub form_field_idx: usize, // 0: Title, 1: Artist, 2: Album, 3: Genre, 4: Save to (Directory), 5: Cover pick, 6: Lyrics, 7: Submit
    /// Caret position (in chars) inside the active text field (0..=3).
    /// Reset to end-of-text whenever the field changes or text is replaced.
    pub form_cursor: usize,
    pub form_url: String,
    pub form_title: String,
    pub form_artist: String,
    pub form_album: String,
    pub form_genre: String,
    pub existing_artists: Vec<String>,
    pub selected_artist_idx: Option<usize>,
    pub existing_albums: Vec<String>,
    pub selected_album_idx: Option<usize>,
    pub suggested_genres: Vec<String>,
    pub selected_genre_idx: Option<usize>,
    pub form_dir: PathBuf,
    pub form_cover_mode: String,
    /// Source-aware lyric availability for the Lyrics row.
    pub lyrics_status: LyricsStatus,
    /// Available subtitle language codes from the probe (for the language picker).
    pub available_lyric_langs: Vec<String>,
    /// Index into `available_lyric_langs` for the user's chosen lyric language.
    pub selected_lyric_lang_idx: usize,
    /// Studio provider set for cover search + final download
    /// (auto/all/web/itunes/deezer/caa/youtube). Cycled with `s` on
    /// the Cover row; `web` includes generic web results.
    pub cover_source: String,
    pub form_lyrics_mode: usize, // 0: All (Manual + Auto), 1: Creator Only (No Auto), 2: Disabled

    // Studio cover candidates for field 4 (None = Auto best, Some(i) = picked).
    pub cover_candidates: Vec<CoverCandidate>,
    pub selected_cover: Option<usize>,
    pub is_cover_loading: bool,
    pub form_custom_cover: Option<String>,

    // Cover Search & Preview Modal
    pub show_cover_picker_modal: bool,
    pub cover_picker_search: String,
    pub cover_picker_input_active: bool,
    pub cover_picker_selected: usize,
    pub cover_preview_art: Option<crate::cover::AlbumArt>,
    pub cover_preview_path: Option<String>,

    // Image file picker modal (to pick a local image file from disk)
    pub show_cover_file_picker: bool,
    pub cover_file_picker: crate::browser::FileBrowser,
    /// Live preview of the highlighted image in the file picker.
    pub file_hover_preview: Option<crate::cover::AlbumArt>,
    pub file_hover_path: Option<String>,

    // Interactive crop-focus editor: fixed 1:1 frame moved over the
    // source image with arrows (focus only applies to center_crop).
    pub show_crop_modal: bool,
    pub crop_cursor: (f32, f32),
    pub crop_img_size: Option<(u32, u32)>,
    /// Local file the crop editor is opened on (custom pick or candidate
    /// cache). Remembered so confirming can pin it as the custom cover:
    /// the final download must go through the local file for `--crop-focus`
    /// to take effect (remote URLs are re-fetched without focus).
    pub crop_source_file: Option<String>,
    /// Live WYSIWYG preview of the 1:1 result at the current focal point,
    /// rebuilt on every frame move (like termshop's downscaled live preview).
    pub crop_preview: Option<crate::cover::AlbumArt>,
    /// Confirmed focal point (0..1) sent as `--crop-focus`, if any.
    pub cover_focus: Option<(f32, f32)>,
    /// A remote image is being staged for the crop editor right now.
    pub crop_staging: bool,

    // Directory picker modal
    pub show_dir_picker: bool,
    pub dir_picker: crate::browser::FileBrowser,

    // Active download tracking
    pub is_downloading: bool,
    pub active_title: String,
    pub active_artist: String,
    pub progress_pct: f32,
    pub speed: String,
    pub eta: String,
    pub current_stage: String,
    pub last_error: Option<String>,
    pub last_completed: Option<String>,
    /// Last time a real progress event arrived (or the download started).
    /// Drives the fake crawl so the bar never looks frozen at 0%.
    last_progress_at: Instant,

    // Monotonic sequence IDs to drop stale async worker events
    pub search_seq: u64,
    pub form_seq: u64,
    pub cover_seq: u64,
    pub download_seq: u64,
}

/// Fake crawl speed (%/s) while no real progress arrives, and the cap it
/// never exceeds (real events always snap past it).
const FAKE_CRAWL_RATE_PCT_PER_SEC: f32 = 3.0;
const FAKE_CRAWL_CAP_PCT: f32 = 95.0;
/// A download counts as stalled when no real progress arrived for this long.
const STALL_THRESHOLD_SECS: u64 = 2;

impl DownloadState {
    pub fn new(initial_dir: &std::path::Path) -> Self {
        Self {
            query: String::new(),
            is_input_active: false,
            is_searching: false,
            search_results: Vec::new(),
            selected_result: 0,
            result_list_state: ratatui::widgets::ListState::default(),
            search_limit: 15,
            search_source: "auto".to_string(),
            search_cover_url: None,

            show_metadata_form: false,
            form_field_idx: 0,
            form_cursor: 0,
            form_url: String::new(),
            form_title: String::new(),
            form_artist: String::new(),
            form_album: String::new(),
            form_genre: String::new(),
            existing_artists: Vec::new(),
            selected_artist_idx: None,
            existing_albums: Vec::new(),
            selected_album_idx: None,
            suggested_genres: Vec::new(),
            selected_genre_idx: None,
            form_dir: initial_dir.to_path_buf(),
            // Default to center_crop so picked local files are cropped,
            // not blur-padded ("auto" falls through to blur in Python).
            form_cover_mode: "center_crop".to_string(),
            lyrics_status: LyricsStatus::Probing,
            available_lyric_langs: Vec::new(),
            selected_lyric_lang_idx: 0,
            cover_source: "auto".to_string(),
            form_lyrics_mode: 0,
            cover_candidates: Vec::new(),
            selected_cover: None,
            is_cover_loading: false,
            form_custom_cover: None,

            show_cover_picker_modal: false,
            cover_picker_search: String::new(),
            cover_picker_input_active: false,
            cover_picker_selected: 0,
            cover_preview_art: None,
            cover_preview_path: None,

            show_cover_file_picker: false,
            cover_file_picker: crate::browser::FileBrowser::new(initial_dir),
            file_hover_preview: None,
            file_hover_path: None,

            show_crop_modal: false,
            crop_cursor: (0.5, 0.5),
            crop_img_size: None,
            crop_source_file: None,
            crop_preview: None,
            cover_focus: None,
            crop_staging: false,

            show_dir_picker: false,
            dir_picker: crate::browser::FileBrowser::for_dirs(initial_dir),

            is_downloading: false,
            active_title: String::new(),
            active_artist: String::new(),
            progress_pct: 0.0,
            speed: String::new(),
            eta: String::new(),
            current_stage: String::new(),
            last_error: None,
            last_completed: None,
            last_progress_at: Instant::now(),

            search_seq: 0,
            form_seq: 0,
            cover_seq: 0,
            download_seq: 0,
        }
    }

    pub fn next_search_seq(&mut self) -> u64 {
        self.search_seq = self.search_seq.wrapping_add(1);
        self.search_seq
    }

    pub fn next_form_seq(&mut self) -> u64 {
        self.form_seq = self.form_seq.wrapping_add(1);
        self.form_seq
    }

    pub fn next_cover_seq(&mut self) -> u64 {
        self.cover_seq = self.cover_seq.wrapping_add(1);
        self.cover_seq
    }

    pub fn next_download_seq(&mut self) -> u64 {
        self.download_seq = self.download_seq.wrapping_add(1);
        self.download_seq
    }

    /// Mutable text of a typeable form field (0: Title, 1: Artist,
    /// 2: Album, 3: Genre). `None` for picker/button rows.
    fn form_text_mut(&mut self, idx: usize) -> Option<&mut String> {
        match idx {
            0 => Some(&mut self.form_title),
            1 => Some(&mut self.form_artist),
            2 => Some(&mut self.form_album),
            3 => Some(&mut self.form_genre),
            _ => None,
        }
    }

    fn form_text(&self, idx: usize) -> Option<&str> {
        match idx {
            0 => Some(&self.form_title),
            1 => Some(&self.form_artist),
            2 => Some(&self.form_album),
            3 => Some(&self.form_genre),
            _ => None,
        }
    }

    /// Switches the active form field, snapping the caret to end-of-text.
    pub fn move_form_field(&mut self, idx: usize) {
        self.form_field_idx = idx;
        self.snap_cursor_to_end();
    }

    /// Puts the caret at end-of-text of the current field.
    /// Call after any programmatic text replacement (suggestion cycling…).
    pub fn snap_cursor_to_end(&mut self) {
        let len = self.form_text(self.form_field_idx).map(|t| t.chars().count()).unwrap_or(0);
        self.form_cursor = len;
    }

    /// Clamps a char index to a valid caret position.
    fn byte_idx(text: &str, char_idx: usize) -> usize {
        text.char_indices()
            .map(|(b, _)| b)
            .nth(char_idx)
            .unwrap_or(text.len())
    }

    pub fn cursor_left(&mut self) {
        self.form_cursor = self.form_cursor.saturating_sub(1);
    }

    pub fn cursor_right(&mut self) {
        let max = self.form_text(self.form_field_idx).map(|t| t.chars().count()).unwrap_or(0);
        if self.form_cursor < max {
            self.form_cursor += 1;
        }
    }

    pub fn cursor_home(&mut self) {
        self.form_cursor = 0;
    }

    pub fn cursor_end(&mut self) {
        self.snap_cursor_to_end();
    }

    /// Inserts a char at the caret and advances it.
    pub fn cursor_insert(&mut self, c: char) {
        let cursor = self.form_cursor;
        if let Some(text) = self.form_text_mut(self.form_field_idx) {
            let byte = Self::byte_idx(text, cursor);
            text.insert(byte, c);
        }
        self.form_cursor = cursor + 1;
    }

    /// Backspace: deletes the char before the caret.
    pub fn cursor_backspace(&mut self) {
        let cursor = self.form_cursor;
        if cursor == 0 {
            return;
        }
        if let Some(text) = self.form_text_mut(self.form_field_idx) {
            let start = Self::byte_idx(text, cursor - 1);
            let end = Self::byte_idx(text, cursor);
            text.drain(start..end);
        }
        self.form_cursor = cursor - 1;
    }

    /// Delete: deletes the char at the caret.
    pub fn cursor_delete(&mut self) {
        let cursor = self.form_cursor;
        let len = self.form_text(self.form_field_idx).map(|t| t.chars().count()).unwrap_or(0);
        if cursor >= len {
            return;
        }
        if let Some(text) = self.form_text_mut(self.form_field_idx) {
            let start = Self::byte_idx(text, cursor);
            let end = Self::byte_idx(text, cursor + 1);
            text.drain(start..end);
        }
    }

    /// Ctrl+W: deletes the word before the caret (then trailing spaces).
    pub fn cursor_delete_word(&mut self) {
        let cursor = self.form_cursor;
        if cursor == 0 {
            return;
        }
        let mut new_cursor = 0;
        if let Some(text) = self.form_text_mut(self.form_field_idx) {
            let chars: Vec<char> = text.chars().collect();
            let mut start = cursor.min(chars.len());
            while start > 0 && chars[start - 1] == ' ' {
                start -= 1;
            }
            while start > 0 && chars[start - 1] != ' ' {
                start -= 1;
            }
            let b_start = Self::byte_idx(text, start);
            let b_end = Self::byte_idx(text, cursor.min(chars.len()));
            text.drain(b_start..b_end);
            new_cursor = start;
        }
        self.form_cursor = new_cursor;
    }

    /// Reloads the file-picker hover preview when the highlighted entry
    /// changed. Images decode + downscale to 400px (cheap); anything
    /// else clears the preview.
    pub fn refresh_file_hover(&mut self) {
        let hovered = self
            .cover_file_picker
            .entries
            .get(self.cover_file_picker.selected)
            .filter(|p| p.is_file())
            .map(|p| p.to_string_lossy().to_string());
        if hovered == self.file_hover_path {
            return;
        }
        self.file_hover_path = hovered.clone();
        self.file_hover_preview = hovered.and_then(|p| {
            image::open(&p)
                .ok()
                .map(crate::cover::AlbumArt::from_dynamic_image)
        });
    }

    /// Source image path for the crop editor: the picked local file,
    /// else the selected/downloaded candidate's cached file, if any.
    pub fn crop_source_path(&self) -> Option<String> {        if let Some(custom) = &self.form_custom_cover {
            if std::path::Path::new(custom).is_file() {
                return Some(custom.clone());
            }
        }
        if let Some(i) = self.selected_cover {
            if let Some(cand) = self.cover_candidates.get(i) {
                if let Some(cached) = &cand.cached_path {
                    if std::path::Path::new(cached).is_file() {
                        return Some(cached.clone());
                    }
                }
            }
        }
        None
    }

    /// Opens the crop-focus editor for the current cover source.
    /// Returns false (with nothing opened) when no image is available.
    pub fn open_crop_modal(&mut self) -> bool {
        let Some(path) = self.crop_source_path() else {
            return false;
        };
        let Ok((w, h)) = image::image_dimensions(&path) else {
            return false;
        };
        if w == 0 || h == 0 {
            return false;
        }
        self.crop_img_size = Some((w, h));
        self.crop_source_file = Some(path);
        self.crop_cursor = self.cover_focus.unwrap_or((0.5, 0.5));
        self.refresh_crop_preview();
        self.show_crop_modal = true;
        true
    }

    /// Rebuilds the live result preview: crops the source to the 1:1
    /// window at the current focal point (same math as Python's
    /// `process_cover_art` center_crop, so WYSIWYG is exact).
    pub fn refresh_crop_preview(&mut self) {
        let art = self.crop_source_file.clone().and_then(|p| image::open(&p).ok()).and_then(|img| {
            let (w, h) = (img.width(), img.height());
            if w == 0 || h == 0 {
                return None;
            }
            let side = w.min(h);
            let (fx, fy) = (self.crop_cursor.0.clamp(0.0, 1.0), self.crop_cursor.1.clamp(0.0, 1.0));
            let max_left = w - side;
            let max_top = h - side;
            let left = ((max_left as f32) * fx).round() as u32;
            let top = ((max_top as f32) * fy).round() as u32;
            let cropped = image::imageops::crop_imm(&img, left.min(max_left), top.min(max_top), side, side).to_image();
            Some(crate::cover::AlbumArt::from_dynamic_image(image::DynamicImage::ImageRgba8(cropped)))
        });
        self.crop_preview = art;
    }

    /// Refresh decoded preview image based on currently selected candidate or custom local cover
    pub fn update_cover_preview(&mut self) {
        let existing = |p: &Option<String>| {
            p.as_ref().filter(|s| std::path::Path::new(s).exists()).cloned()
        };
        let candidate_at = |idx: usize| -> Option<String> {
            let cand_idx = idx.min(self.cover_candidates.len().saturating_sub(1));
            self.cover_candidates
                .get(cand_idx)
                .and_then(|c| existing(&c.cached_path))
        };

        let path_to_load = if !self.show_cover_picker_modal {
            if self.form_custom_cover.is_some() {
                existing(&self.form_custom_cover)
            } else if !self.cover_candidates.is_empty() {
                candidate_at(self.selected_cover.unwrap_or(0))
            } else {
                None
            }
        } else if self.cover_picker_selected == 0 {
            existing(&self.form_custom_cover)
        } else if !self.cover_candidates.is_empty() {
            candidate_at(self.cover_picker_selected - 1)
        } else {
            None
        };

        if path_to_load != self.cover_preview_path {
            self.cover_preview_path = path_to_load.clone();
            self.cover_preview_art = match path_to_load {
                Some(ref p) => match image::open(p) {
                    Ok(img) => Some(crate::cover::AlbumArt::from_dynamic_image(img)),
                    Err(_) => None,
                },
                None => None,
            };
        }
    }

    /// Records a real progress event from the backend (resets the stall clock).
    pub fn set_progress(&mut self, percent: f32, speed: String, eta: String, stage: String) {
        self.progress_pct = percent;
        self.speed = speed;
        self.eta = eta;
        self.current_stage = stage;
        self.last_progress_at = Instant::now();
    }

    /// Resets progress tracking when a new download starts.
    pub fn reset_progress(&mut self) {
        self.progress_pct = 0.0;
        self.speed.clear();
        self.eta.clear();
        self.last_progress_at = Instant::now();
    }

    /// True while a download runs but no real progress arrived recently
    /// (lyrics / iTunes / tagging stages emit no percentages).
    pub fn is_stalled(&self) -> bool {
        self.is_downloading && self.last_progress_at.elapsed().as_secs() >= STALL_THRESHOLD_SECS
    }

    /// Percentage shown on the gauge: the real value, or a slow fake crawl
    /// toward the cap while stalled so the bar never freezes at 0%.
    /// Real events always win via `max` (monotonic within one download).
    pub fn display_pct(&self) -> u16 {
        if !self.is_downloading {
            return (self.progress_pct as u16).min(100);
        }
        let elapsed = self.last_progress_at.elapsed().as_secs_f32();
        let fake = (self.progress_pct + elapsed * FAKE_CRAWL_RATE_PCT_PER_SEC).min(FAKE_CRAWL_CAP_PCT);
        (self.progress_pct.max(fake) as u16).min(100)
    }

    /// Expands search limit by +10 results up to a maximum of 50.
    pub fn expand_search_limit(&mut self) -> usize {
        self.search_limit = (self.search_limit + 10).min(50);
        self.search_limit
    }

    /// Cycles the search provider policy and returns the new value.
    pub fn cycle_search_source(&mut self, dir: i32) -> String {
        let cur = SEARCH_SOURCE_PRESETS
            .iter()
            .position(|s| *s == self.search_source)
            .unwrap_or(0);
        let len = SEARCH_SOURCE_PRESETS.len() as i32;
        let next = SEARCH_SOURCE_PRESETS[((cur as i32 + dir).rem_euclid(len)) as usize];
        self.search_source = next.to_string();
        self.search_source.clone()
    }
}

/// Provider policies shown in the search bar (`Ctrl+S` / `S` cycles).
pub const SEARCH_SOURCE_PRESETS: [&str; 7] = [
    "auto",
    "spotify",
    "musicbrainz",
    "deezer",
    "itunes",
    "youtube",
    "all",
];

impl DownloadState {
    /// Human-friendly label for the active source policy.
    pub fn search_source_label(&self) -> &'static str {
        match self.search_source.as_str() {
            "spotify" => "Spotify",
            "musicbrainz" => "MusicBrainz",
            "deezer" => "Deezer",
            "itunes" => "iTunes",
            "youtube" => "YouTube",
            "all" => "All sources",
            _ => "Auto (official)",
        }
    }

    /// Returns the currently selected lyric language code (if any), else None.
    pub fn selected_lyric_lang(&self) -> Option<String> {
        if self.available_lyric_langs.is_empty() {
            None
        } else {
            Some(self.available_lyric_langs[self.selected_lyric_lang_idx].clone())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration as StdDuration;

    #[test]
    fn test_display_pct_crawls_while_stalled_and_caps() {
        let mut state = DownloadState::new(std::path::Path::new("/tmp"));
        assert!(!state.is_stalled());
        assert_eq!(state.display_pct(), 0);

        state.is_downloading = true;
        state.reset_progress();
        assert!(!state.is_stalled());
        assert_eq!(state.display_pct(), 0);

        // 10s without real events: fake crawl at 3%/s -> 30%, flagged stalled.
        state.last_progress_at = Instant::now() - StdDuration::from_secs(10);
        assert!(state.is_stalled());
        assert_eq!(state.display_pct(), 30);

        // Long stalls never pose as near-done: capped at 95%.
        state.last_progress_at = Instant::now() - StdDuration::from_secs(1000);
        assert_eq!(state.display_pct(), 95);

        // A fresh real event resets the clock and always wins.
        state.set_progress(40.0, String::new(), String::new(), "Downloading...".into());
        assert!(!state.is_stalled());
        assert_eq!(state.display_pct(), 40);

        // Real values above the fake cap pass through untouched.
        state.set_progress(97.0, String::new(), String::new(), "Downloading...".into());
        assert_eq!(state.display_pct(), 97);
    }

    #[test]
    fn test_update_cover_preview_loads_image() {
        let mut state = DownloadState::new(std::path::Path::new("/tmp"));
        let temp_img = std::env::temp_dir().join("test_cover_preview.png");
        let img = image::RgbImage::new(10, 10);
        let _ = img.save(&temp_img);

        state.form_custom_cover = Some(temp_img.to_string_lossy().to_string());
        state.update_cover_preview();

        assert!(state.cover_preview_art.is_some());
        assert_eq!(state.cover_preview_path, Some(temp_img.to_string_lossy().to_string()));

        let _ = std::fs::remove_file(&temp_img);
    }

    #[test]
    fn test_open_crop_modal_with_local_file() {        let mut state = DownloadState::new(std::path::Path::new("/tmp"));
        // Wide image so the 1:1 frame can actually move.
        let wide = std::env::temp_dir().join("test_crop_wide.png");
        let img = image::RgbImage::new(400, 200);
        let _ = img.save(&wide);

        state.form_custom_cover = Some(wide.to_string_lossy().to_string());
        assert!(state.open_crop_modal());
        assert!(state.show_crop_modal);
        assert_eq!(state.crop_img_size, Some((400, 200)));

        let _ = std::fs::remove_file(&wide);
    }

    #[test]
    fn test_crop_preview_matches_final_crop_math() {
        use image::{Rgb, RgbImage, Rgba};
        let mut state = DownloadState::new(std::path::Path::new("/tmp"));
        // Left half blue, right half red.
        let path = std::env::temp_dir().join("test_crop_wysiwyg.png");
        let mut raw = RgbImage::new(400, 200);
        for (x, _, px) in raw.enumerate_pixels_mut() {
            *px = if x < 200 { Rgb([30, 30, 200]) } else { Rgb([200, 30, 30]) };
        }
        let _ = raw.save(&path);

        state.form_custom_cover = Some(path.to_string_lossy().to_string());
        assert!(state.open_crop_modal());
        // Focus hard left: 200x200 window at x=0 must be all blue.
        state.crop_cursor = (0.0, 0.5);
        state.refresh_crop_preview();
        let art = state.crop_preview.as_ref().expect("preview must exist");
        let img = art.image.as_ref().expect("preview pixels must exist");
        assert_eq!((img.width(), img.height()), (200, 200));
        assert_eq!(*img.get_pixel(0, 0), Rgba([30, 30, 200, 255]));
        assert_eq!(*img.get_pixel(199, 199), Rgba([30, 30, 200, 255]));

        // Focus hard right: window at x=200 must be all red.
        state.crop_cursor = (1.0, 0.5);
        state.refresh_crop_preview();
        let art = state.crop_preview.as_ref().expect("preview must exist");
        let img = art.image.as_ref().expect("preview pixels must exist");
        assert_eq!(*img.get_pixel(0, 0), Rgba([200, 30, 30, 255]));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn test_cycle_search_source_presets_and_labels() {
        let mut state = DownloadState::new(std::path::Path::new("/tmp"));
        assert_eq!(state.search_source, "auto");
        assert_eq!(state.search_source_label(), "Auto (official)");
        assert_eq!(state.cycle_search_source(1), "spotify");
        assert_eq!(state.search_source_label(), "Spotify");
        assert_eq!(state.cycle_search_source(1), "musicbrainz");
        assert_eq!(state.search_source_label(), "MusicBrainz");
        assert_eq!(state.cycle_search_source(1), "deezer");
        assert_eq!(state.cycle_search_source(-1), "musicbrainz");
        assert_eq!(state.cycle_search_source(-1), "spotify");
        // Wraps around both directions.
        assert_eq!(state.cycle_search_source(-1), "auto");
        assert_eq!(state.cycle_search_source(-1), "all");
        assert_eq!(state.search_source_label(), "All sources");
    }

    #[test]
    fn test_expand_search_limit() {        let mut state = DownloadState::new(std::path::Path::new("/tmp"));
        assert_eq!(state.search_limit, 15);
        assert_eq!(state.expand_search_limit(), 25);
        assert_eq!(state.expand_search_limit(), 35);
        assert_eq!(state.expand_search_limit(), 45);
        assert_eq!(state.expand_search_limit(), 50); // caps at 50
        assert_eq!(state.expand_search_limit(), 50);
    }
}
