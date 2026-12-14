use std::{
    io::{BufRead, BufReader, Read},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        mpsc::{channel, Receiver, Sender},
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    thread,
};
use serde::Deserialize;

use super::events::{CoverCandidate, DownloadEvent, DownloadRequest, SearchItem};

#[derive(Deserialize)]
struct RawSearchResult {
    items: Option<Vec<SearchItem>>,
}

#[derive(Deserialize)]
struct RawInfoData {
    url: String,
    title: String,
    artist: String,
    #[serde(default)]
    album: Option<String>,
    #[serde(default)]
    source: Option<String>,
    #[serde(default)]
    cover_url: Option<String>,
    #[serde(default)]
    has_lyrics: Option<bool>,
    #[serde(default, alias = "available_langs")]
    lyrics_langs: Vec<String>,
    #[serde(default)]
    duration_secs: u64,
}

#[derive(Deserialize)]
struct RawInfoResult {
    data: Option<RawInfoData>,
}

#[derive(Deserialize)]
struct RawCoverResult {
    items: Option<Vec<CoverCandidate>>,
}

#[derive(Deserialize)]
struct RawLyricsProbe {
    #[serde(rename = "type")]
    _event_type: Option<String>,
    /// Preferred provider: "lrclib" or "youtube".
    #[serde(default)]
    source: String,
    #[serde(default)]
    has_manual: bool,
    #[serde(default)]
    has_auto: bool,
    #[serde(default, rename = "langs")]
    available_langs: Vec<String>,
}

#[derive(Deserialize)]
struct RawStaged {
    path: Option<String>,
}

#[derive(Deserialize)]
struct RawEvent {
    #[serde(rename = "type")]
    event_type: String,
    percent: Option<f32>,
    speed: Option<String>,
    eta: Option<String>,
    stage: Option<String>,
    #[serde(alias = "audio_path")]
    mp3_path: Option<String>,
    #[serde(alias = "lyric_path")]
    lrc_path: Option<String>,
    #[serde(alias = "lyric_lang")]
    lyric_lang: Option<String>,
    title: Option<String>,
    artist: Option<String>,
    message: Option<String>,
    cover_source: Option<String>,
}

pub struct Downloader {
    sender: Sender<DownloadEvent>,
    pub receiver: Receiver<DownloadEvent>,
    /// All live download child pids. Previously only the newest pid was
    /// remembered, so overlapping downloads orphaned `yt-dlp + ffmpeg`.
    /// Now `cancel()` kills every tracked pid (TERM then KILL).
    child_pids: Arc<Mutex<Vec<u32>>>,
    active_aux_tasks: Arc<AtomicUsize>,
}

const MAX_AUX_TASKS: usize = 4;

struct AuxTaskPermit {
    active: Arc<AtomicUsize>,
}

impl Drop for AuxTaskPermit {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::AcqRel);
    }
}

fn format_python_error(stderr: &str, default_msg: &str) -> String {
    let trimmed = stderr.trim();
    if trimmed.contains("No module named 'yt_dlp'")
        || trimmed.contains("No module named 'mutagen'")
        || trimmed.contains("No module named 'PIL'")
    {
        return "Missing Python dependencies. Run: pip install yt-dlp pillow mutagen".to_string();
    }
    if trimmed.contains("ffmpeg")
        && (trimmed.contains("not found")
            || trimmed.contains("No such file")
            || trimmed.contains("not installed"))
    {
        return "ffmpeg not found. Install it with your package manager (e.g. 'sudo pacman -S ffmpeg', 'sudo apt install ffmpeg').".to_string();
    }
    if trimmed.is_empty() {
        return default_msg.to_string();
    }
    let lines: Vec<&str> = trimmed.lines().filter(|l| !l.trim().is_empty()).collect();
    if let Some(err_line) = lines.iter().rev().find(|l| {
        l.contains("Error") || l.contains("ERROR") || l.contains("Exception")
    }) {
        err_line.trim().to_string()
    } else if let Some(last) = lines.last() {
        last.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

/// Strips any carriage-return (`\r`) progress prefix emitted before a JSON event line.
pub(crate) fn clean_stdout_json_line(raw: &str) -> &str {
    raw.rsplit('\r').next().unwrap_or(raw).trim()
}

pub(crate) fn extract_json_error(stdout: &str, stderr: &str, default_msg: &str) -> String {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(stdout.trim()) {
        if let Some(msg) = v.get("message").and_then(|m| m.as_str()) {
            if !msg.trim().is_empty() {
                return msg.trim().to_string();
            }
        }
    }
    format_python_error(stderr, default_msg)
}

fn format_spawn_error(action: &str, e: &std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        "Python 3 ('python3') not found on system. Please install python3.".to_string()
    } else {
        format!("Failed to {action}: {e}")
    }
}

impl Downloader {
    pub fn new() -> Self {
        let (sender, receiver) = channel();
        Self {
            sender,
            receiver,
            child_pids: Arc::new(Mutex::new(Vec::new())),
            active_aux_tasks: Arc::new(AtomicUsize::new(0)),
        }
    }

    fn try_aux_task(&self) -> Option<AuxTaskPermit> {
        self.active_aux_tasks
            .try_update(Ordering::AcqRel, Ordering::Acquire, |active| {
                (active < MAX_AUX_TASKS).then_some(active + 1)
            })
            .ok()
            .map(|_| AuxTaskPermit {
                active: Arc::clone(&self.active_aux_tasks),
            })
    }

    pub fn cancel(&self) {
        let pids: Vec<u32> = if let Ok(mut lock) = self.child_pids.lock() {
            lock.drain(..).collect()
        } else {
            return;
        };
        if pids.is_empty() {
            return;
        }
        #[cfg(unix)]
        thread::spawn(move || {
            for &pid in &pids {
                // TERM the process group first (yt-dlp spawns ffmpeg
                // children), then the pid itself.
                let _ = Command::new("kill")
                    .args(["-TERM", &format!("-{pid}")])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                let _ = Command::new("kill")
                    .args(["-TERM", &pid.to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            thread::sleep(std::time::Duration::from_millis(200));
            for &pid in &pids {
                let _ = Command::new("kill")
                    .args(["-KILL", &format!("-{pid}")])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
                let _ = Command::new("kill")
                    .args(["-KILL", &pid.to_string()])
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
        });
        #[cfg(not(unix))]
        {
            let _ = pids;
        }
    }

    pub fn find_script() -> PathBuf {
        // 1. Explicit override via environment variable
        if let Ok(env_path) = std::env::var("LYRA_PYTHON_SCRIPT") {
            let p = PathBuf::from(env_path);
            if p.exists() {
                return p;
            }
        }

        // 2. Relative to current working directory (e.g. developing inside repo root or MusicPlayer)
        let cwd_candidates = [
            PathBuf::from("main.py"),
            PathBuf::from("../main.py"),
            PathBuf::from("../../main.py"),
        ];
        for c in &cwd_candidates {
            if c.exists() && c.parent().unwrap_or(std::path::Path::new("")).join("lyra").exists() {
                if let Ok(abs) = c.canonicalize() {
                    return abs;
                }
                return c.clone();
            }
        }

        // 3. Search relative to the running executable directory
        if let Ok(exe) = std::env::current_exe() {
            let mut curr = exe.parent();
            while let Some(parent) = curr {
                let candidate = parent.join("main.py");
                if candidate.exists() && parent.join("lyra").exists() {
                    return candidate;
                }
                curr = parent.parent();
            }
        }

        // 4. Check known development repo locations in user's home directory
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            let dev_paths = [
                home.join("projects/lyra/main.py"),
                home.join("project/lyra/main.py"),
                home.join("lyra/main.py"),
                home.join("code/lyra/main.py"),
                home.join("src/lyra/main.py"),
            ];
            for p in &dev_paths {
                if p.exists() && p.parent().map(|d| d.join("lyra").exists()).unwrap_or(false) {
                    return p.clone();
                }
            }
        }

        // 5. Check standard user data / config directories
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            let user_paths = [
                home.join(".local/share/lyra/scripts/main.py"),
                home.join(".local/share/lyra/main.py"),
                home.join(".config/lyra/scripts/main.py"),
                home.join(".config/lyra/main.py"),
            ];
            for p in &user_paths {
                if p.exists() {
                    return p.clone();
                }
            }
        }

        // 6. Standalone binary fallback: extract embedded Python helper scripts
        if let Some(extracted) = super::embed::ensure_extracted_scripts() {
            return extracted;
        }

        PathBuf::from("main.py")
    }

    pub fn search(&self, query: String, seq: u64) {
        self.search_with_limit(query, 15, "auto".to_string(), seq);
    }

    pub fn search_with_limit(&self, query: String, limit: usize, source: String, seq: u64) {
        let sender = self.sender.clone();
        let script = Self::find_script();
        let Some(_permit) = self.try_aux_task() else {
            let _ = sender.send(DownloadEvent::SearchError {
                seq,
                message: "Too many background requests; please wait a moment.".to_string(),
            });
            return;
        };
        let _ = sender.send(DownloadEvent::Searching);

        thread::spawn(move || {
            let _permit = _permit;
            let script_dir = script.parent().unwrap_or(std::path::Path::new("."));
            let output = Command::new("python3")
                .env("PYTHONPATH", script_dir)
                .arg(&script)
                .arg("search")
                .arg(&query)
                .arg("--limit")
                .arg(limit.to_string())
                .arg("--source")
                .arg(&source)
                .arg("--json")
                .output();

            match output {
                Ok(out) => {
                    let text = String::from_utf8_lossy(&out.stdout);
                    if let Ok(res) = serde_json::from_str::<RawSearchResult>(text.trim()) {
                        if let Some(items) = res.items {
                            let _ = sender.send(DownloadEvent::SearchResults { seq, items });
                            return;
                        }
                    }
                    let err = String::from_utf8_lossy(&out.stderr);
                    let msg = extract_json_error(&text, &err, "No search results found.");
                    let _ = sender.send(DownloadEvent::SearchError {
                        seq,
                        message: msg,
                    });
                }
                Err(e) => {
                    let _ = sender.send(DownloadEvent::SearchError {
                        seq,
                        message: format_spawn_error("run search", &e),
                    });
                }
            }
        });
    }

    /// Resolves an official music result (Spotify/Deezer/iTunes) to a
    /// downloadable YouTube video, enriching metadata through LRCLIB.
    pub fn resolve_item(
        &self,
        artist: String,
        title: String,
        album: String,
        duration_secs: u64,
        source: String,
        cover_url: String,
        year: String,
        seq: u64,
    ) {
        let sender = self.sender.clone();
        let script = Self::find_script();
        let Some(_permit) = self.try_aux_task() else {
            let _ = sender.send(DownloadEvent::SearchError {
                seq,
                message: "Too many background requests; please wait a moment.".to_string(),
            });
            return;
        };
        let _ = sender.send(DownloadEvent::Searching);

        thread::spawn(move || {
            let _permit = _permit;
            let script_dir = script.parent().unwrap_or(std::path::Path::new("."));
            let mut cmd = Command::new("python3");
            cmd.env("PYTHONPATH", script_dir)
                .arg(&script)
                .arg("resolve")
                .arg("--artist")
                .arg(&artist)
                .arg("--title")
                .arg(&title)
                .arg("--album")
                .arg(&album)
                .arg("--source")
                .arg(&source)
                .arg("--year")
                .arg(&year)
                .arg("--json");
            if duration_secs > 0 {
                cmd.arg("--duration").arg(duration_secs.to_string());
            }
            if !cover_url.is_empty() {
                cmd.arg("--cover-url").arg(&cover_url);
            }

            match cmd.output() {
                Ok(out) => {
                    let text = String::from_utf8_lossy(&out.stdout);
                    if let Ok(res) = serde_json::from_str::<RawInfoResult>(text.trim()) {
                        if let Some(data) = res.data {
                            let _ = sender.send(DownloadEvent::InfoLoaded {
                                seq,
                                url: data.url,
                                title: data.title,
                                artist: data.artist,
                                album: data.album,
                                source: data.source,
                                cover_url: data.cover_url,
                                has_lyrics: data.has_lyrics,
                                lyric_langs: data.lyrics_langs,
                                duration_secs: data.duration_secs,
                            });
                            return;
                        }
                    }
                    let err = String::from_utf8_lossy(&out.stderr);
                    let msg = extract_json_error(&text, &err, "No downloadable match found.");
                    let _ = sender.send(DownloadEvent::SearchError {
                        seq,
                        message: msg,
                    });
                }
                Err(e) => {
                    let _ = sender.send(DownloadEvent::SearchError {
                        seq,
                        message: format_spawn_error("resolve track", &e),
                    });
                }
            }
        });
    }

    pub fn fetch_info(&self, url: String, seq: u64) {
        let sender = self.sender.clone();
        let script = Self::find_script();
        let Some(_permit) = self.try_aux_task() else {
            let _ = sender.send(DownloadEvent::SearchError {
                seq,
                message: "Too many background requests; please wait a moment.".to_string(),
            });
            return;
        };

        thread::spawn(move || {
            let _permit = _permit;
            let script_dir = script.parent().unwrap_or(std::path::Path::new("."));
            let output = Command::new("python3")
                .env("PYTHONPATH", script_dir)
                .arg(&script)
                .arg("info")
                .arg(&url)
                .arg("--json")
                .output();

            match output {
                Ok(out) => {
                    let text = String::from_utf8_lossy(&out.stdout);
                    if let Ok(res) = serde_json::from_str::<RawInfoResult>(text.trim()) {
                        if let Some(data) = res.data {
                            let _ = sender.send(DownloadEvent::InfoLoaded {
                                seq,
                                url: data.url,
                                title: data.title,
                                artist: data.artist,
                                album: data.album,
                                source: data.source,
                                cover_url: data.cover_url,
                                has_lyrics: data.has_lyrics,
                                lyric_langs: data.lyrics_langs,
                                duration_secs: data.duration_secs,
                            });
                            return;
                        }
                    }
                    let err = String::from_utf8_lossy(&out.stderr);
                    let msg = extract_json_error(&text, &err, "Failed to parse video info");
                    let _ = sender.send(DownloadEvent::SearchError {
                        seq,
                        message: msg,
                    });
                }
                Err(e) => {
                    let _ = sender.send(DownloadEvent::SearchError {
                        seq,
                        message: format_spawn_error("fetch info", &e),
                    });
                }
            }
        });
    }

    /// Probes lyric availability for the Lyrics-row badge. Combines the
    /// LRCLIB (metadata) and YouTube-caption checks in one background call;
    /// failures are silent so a failed probe can't clobber the form.
    pub fn probe_lyrics(
        &self,
        url: String,
        artist: String,
        title: String,
        album: String,
        duration: u64,
        seq: u64,
    ) {
        let sender = self.sender.clone();
        let script = Self::find_script();
        let Some(_permit) = self.try_aux_task() else {
            return;
        };

        thread::spawn(move || {
            let _permit = _permit;
            let script_dir = script.parent().unwrap_or(std::path::Path::new("."));
            let mut cmd = Command::new("python3");
            cmd.env("PYTHONPATH", script_dir)
                .arg(&script)
                .arg("probe-lyrics");
            if !url.trim().is_empty() {
                cmd.arg(&url);
            }
            cmd.arg("--artist")
                .arg(&artist)
                .arg("--title")
                .arg(&title)
                .arg("--album")
                .arg(&album)
                .arg("--json");
            if duration > 0 {
                cmd.arg("--duration").arg(duration.to_string());
            }

            match cmd.output() {
                Ok(out) => {
                    let text = String::from_utf8_lossy(&out.stdout);
                    if let Ok(probe) = serde_json::from_str::<RawLyricsProbe>(text.trim()) {
                        let _ = sender.send(DownloadEvent::LyricsProbe {
                            seq,
                            source: probe.source,
                            has_manual: probe.has_manual,
                            has_auto: probe.has_auto,
                            available_langs: probe.available_langs,
                        });
                    }
                }
                Err(_) => {}
            }
        });
    }

    /// Downloads a remote cover image into the local disk cache so the
    /// crop editor can work on it. Emits `ImageStaged` on success or
    /// `ImageStageFailed` on failure so `crop_staging` never gets stuck.
    pub fn stage_image_for_crop(&self, url: String, seq: u64) {
        let sender = self.sender.clone();
        let script = Self::find_script();
        let Some(_permit) = self.try_aux_task() else {
            let _ = sender.send(DownloadEvent::ImageStageFailed {
                seq,
                message: "Too many background requests; please wait a moment.".to_string(),
            });
            return;
        };

        thread::spawn(move || {
            let _permit = _permit;
            let script_dir = script.parent().unwrap_or(std::path::Path::new("."));
            let output = Command::new("python3")
                .env("PYTHONPATH", script_dir)
                .arg(&script)
                .arg("stage-image")
                .arg(&url)
                .arg("--json")
                .output();

            match output {
                Ok(out) => {
                    let text = String::from_utf8_lossy(&out.stdout);
                    if let Ok(staged) = serde_json::from_str::<RawStaged>(text.trim()) {
                        if let Some(path) = staged.path {
                            if std::path::Path::new(&path).is_file() {
                                let _ = sender.send(DownloadEvent::ImageStaged { seq, path });
                                return;
                            }
                        }
                    }
                    let err = String::from_utf8_lossy(&out.stderr);
                    let msg = extract_json_error(&text, &err, "Failed to stage image for crop.");
                    let _ = sender.send(DownloadEvent::ImageStageFailed { seq, message: msg });
                }
                Err(e) => {
                    let _ = sender.send(DownloadEvent::ImageStageFailed {
                        seq,
                        message: format_spawn_error("stage image", &e),
                    });
                }
            }
        });
    }

    pub fn fetch_covers_query(
        &self,
        artist: String,
        title: String,
        query: Option<String>,
        source: Option<String>,
        seq: u64,
    ) {
        let sender = self.sender.clone();
        let script = Self::find_script();
        let Some(_permit) = self.try_aux_task() else {
            let _ = sender.send(DownloadEvent::CoverResults {
                seq,
                items: Vec::new(),
            });
            return;
        };
        let _ = sender.send(DownloadEvent::CoverLoading);

        thread::spawn(move || {
            let _permit = _permit;
            let script_dir = script.parent().unwrap_or(std::path::Path::new("."));
            let mut cmd = Command::new("python3");
            cmd.env("PYTHONPATH", script_dir)
                .arg(&script)
                .arg("cover");

            if let Some(q) = query.filter(|s| !s.trim().is_empty()) {
                cmd.arg(q.trim());
            } else {
                if !artist.is_empty() {
                    cmd.arg("--artist").arg(&artist);
                }
                if !title.is_empty() {
                    cmd.arg("--title").arg(&title);
                }
            }

            let src = source.unwrap_or_else(|| "auto".to_string());
            cmd.arg("--source").arg(src);
            cmd.arg("--limit").arg("16");
            cmd.arg("--json");

            let output = cmd.output();
            match output {
                Ok(out) => {
                    let text = String::from_utf8_lossy(&out.stdout);
                    if let Ok(res) = serde_json::from_str::<RawCoverResult>(text.trim()) {
                        let items = res.items.unwrap_or_default();
                        let _ = sender.send(DownloadEvent::CoverResults { seq, items });
                        return;
                    }
                    let _ = sender.send(DownloadEvent::CoverResults {
                        seq,
                        items: Vec::new(),
                    });
                }
                Err(_) => {
                    let _ = sender.send(DownloadEvent::CoverResults {
                        seq,
                        items: Vec::new(),
                    });
                }
            }
        });
    }

    pub fn start_download(&self, req: DownloadRequest, seq: u64) {
        let sender = self.sender.clone();
        let script = Self::find_script();
        let child_pids_clone = Arc::clone(&self.child_pids);

        thread::spawn(move || {
            let script_dir = script.parent().unwrap_or(std::path::Path::new("."));
            let mut cmd = Command::new("python3");
            cmd.env("PYTHONPATH", script_dir)
                .arg(&script)
                .arg("get")
                .arg(&req.url)
                .arg("-o")
                .arg(&req.output_dir)
                .arg("--cover-mode")
                .arg(&req.cover_mode)
                .arg("--cover-source")
                .arg(req.cover_source.clone())
                .arg("--title")
                .arg(&req.title)
                .arg("--name")
                .arg(format!("{} - {}", req.artist, req.title))
                .arg("--singer")
                .arg(&req.artist)
                .arg("--json")
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());

            let cover_arg = req
                .custom_cover
                .as_ref()
                .filter(|s| !s.is_empty())
                .or(req.cover_url.as_ref().filter(|s| !s.is_empty()));
            if let Some(cov) = cover_arg {
                cmd.arg("--cover").arg(cov);
            }

            if let Some((fx, fy)) = req.cover_focus {
                cmd.arg("--crop-focus").arg(format!("{fx:.3} {fy:.3}"));
            }

            if !req.album.is_empty() {
                cmd.arg("--album").arg(&req.album);
            }

            if let Some(genre) = &req.genre {
                if !genre.trim().is_empty() {
                    cmd.arg("--genre").arg(genre.trim());
                }
            }

            if req.no_lyrics {
                cmd.arg("--no-lyrics");
            } else if req.no_auto_lyrics {
                cmd.arg("--no-auto-lyrics");
            }

            if let Some(lang) = &req.lyrics_lang {
                if !lang.is_empty() {
                    cmd.arg("--lyrics-lang").arg(lang);
                }
            }

            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                cmd.process_group(0);
            }

            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    let _ = sender.send(DownloadEvent::Error {
                        seq: Some(seq),
                        message: format_spawn_error("start download process", &e),
                    });
                    return;
                }
            };

            let pid = child.id();
            if let Ok(mut lock) = child_pids_clone.lock() {
                lock.push(pid);
            }

            // Concurrently drain stderr in a separate thread to prevent pipe buffer deadlock
            let stderr_handle = if let Some(stderr) = child.stderr.take() {
                Some(thread::spawn(move || {
                    let mut reader = BufReader::new(stderr);
                    let mut err_str = String::new();
                    let _ = reader.read_to_string(&mut err_str);
                    err_str
                }))
            } else {
                None
            };

            let mut completed = false;
            let mut error_emitted = false;

            if let Some(stdout) = child.stdout.take() {
                let reader = BufReader::new(stdout);
                for line in reader.lines().flatten() {
                    let line = clean_stdout_json_line(&line);
                    if line.starts_with('{') {
                        if let Ok(ev) = serde_json::from_str::<RawEvent>(line) {
                            match ev.event_type.as_str() {
                                "progress" => {
                                    let _ = sender.send(DownloadEvent::Progress {
                                        seq,
                                        percent: ev.percent.unwrap_or(0.0),
                                        speed: ev.speed.unwrap_or_default(),
                                        eta: ev.eta.unwrap_or_default(),
                                        stage: ev.stage.unwrap_or_else(|| "Downloading...".into()),
                                    });
                                }
                                "status" => {
                                    if let Some(st) = ev.stage {
                                        let _ = sender.send(DownloadEvent::Status { seq, stage: st });
                                    }
                                }
                                "done" => {
                                    completed = true;
                                    let _ = sender.send(DownloadEvent::Completed {
                                        seq,
                                        title: ev.title.unwrap_or_else(|| req.title.clone()),
                                        artist: ev.artist.unwrap_or_else(|| req.artist.clone()),
                                        mp3_path: ev.mp3_path.unwrap_or_default(),
                                        lrc_path: ev.lrc_path,
                                        lyric_lang: ev.lyric_lang,
                                        cover_source: ev.cover_source,
                                    });
                                }
                                "error" => {
                                    error_emitted = true;
                                    let _ = sender.send(DownloadEvent::Error {
                                        seq: Some(seq),
                                        message: ev.message.unwrap_or_else(|| "Unknown error occurred".into()),
                                    });
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }

            let stderr_output = if let Some(handle) = stderr_handle {
                handle.join().unwrap_or_default()
            } else {
                String::new()
            };

            let wait_res = child.wait();

            if let Ok(mut lock) = child_pids_clone.lock() {
                lock.retain(|&p| p != pid);
            }

            // Check if process finished cleanly with Completed or Error
            if !completed && !error_emitted {
                let stderr_trimmed = stderr_output.trim();
                let mut err_msg = if !stderr_trimmed.is_empty() {
                    format_python_error(stderr_trimmed, "")
                } else {
                    String::new()
                };

                if err_msg.is_empty() {
                    match wait_res {
                        Ok(status) => {
                            if !status.success() {
                                err_msg = match status.code() {
                                    Some(code) => format!("Download process failed with exit code {code}"),
                                    None => "Download process terminated unexpectedly".to_string(),
                                };
                            } else {
                                err_msg = "Download process completed without emitting results".to_string();
                            }
                        }
                        Err(e) => {
                            err_msg = format!("Failed to wait for download process: {e}");
                        }
                    }
                }

                let _ = sender.send(DownloadEvent::Error {
                    seq: Some(seq),
                    message: err_msg,
                });
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_find_script_always_resolves_existing_script() {
        let script = Downloader::find_script();
        assert!(script.exists(), "Resolved script '{:?}' must exist", script);
        assert!(script.ends_with("main.py"), "Script must be main.py");
    }

    #[test]
    fn test_downloader_emits_error_on_invalid_url() {
        let downloader = Downloader::new();
        downloader.start_download(DownloadRequest {
            url: "https://www.youtube.com/watch?v=invalid_test_fail_id".to_string(),
            output_dir: PathBuf::from("/tmp"),
            title: "Test".to_string(),
            artist: "Test".to_string(),
            album: "".to_string(),
            genre: None,
            cover_mode: "blur_pad".to_string(),
            cover_source: "auto".to_string(),
            cover_focus: None,
            cover_url: None,
            custom_cover: None,
            no_lyrics: false,
            no_auto_lyrics: false,
            lyrics_lang: None,
        }, 1);

        let start = std::time::Instant::now();
        let mut got_error = false;
        while start.elapsed() < std::time::Duration::from_secs(10) {
            if let Ok(event) = downloader.receiver.recv_timeout(std::time::Duration::from_millis(500)) {
                if let DownloadEvent::Error { message, .. } = event {
                    assert!(!message.is_empty(), "Error message should not be empty");
                    got_error = true;
                    break;
                }
            }
        }
        assert!(got_error, "Expected DownloadEvent::Error on invalid URL");
    }

    #[test]
    fn test_format_python_error_mentions_missing_tools() {
        let modules = format_python_error("ModuleNotFoundError: No module named 'yt_dlp'", "");
        assert!(modules.contains("pip install yt-dlp pillow mutagen"));

        let ffmpeg = format_python_error("ERROR: ffmpeg not found. Please install it.", "");
        assert!(ffmpeg.contains("ffmpeg not found"));

        assert_eq!(format_python_error("", "fallback"), "fallback");
    }

    #[test]
    fn test_extract_json_error_prefers_stdout_json_message() {
        let stdout = r#"{"type": "error", "message": "Spotify search is not configured."}"#;
        let msg = extract_json_error(stdout, "", "No search results found.");
        assert_eq!(msg, "Spotify search is not configured.");
    }

    #[test]
    fn test_clean_stdout_json_line_strips_cr_progress_prefix() {
        let raw = "\r[download]  14.8% of 3.37MiB at 1.20MiB/s ETA 00:02\r{\"type\":\"progress\",\"percent\":14.8,\"speed\":\"1.20MiB/s\",\"eta\":\"00:02\",\"stage\":\"Downloading audio stream...\"}";
        let cleaned = clean_stdout_json_line(raw);
        assert!(cleaned.starts_with('{'));
        let ev: RawEvent = serde_json::from_str(cleaned).expect("must parse JSON after CR");
        assert_eq!(ev.event_type, "progress");
        assert_eq!(ev.percent, Some(14.8));

        let status_raw = "[download] 100% of 3.37MiB\r{\"type\":\"status\",\"stage\":\"Converting to MP3 audio...\"}";
        let status_ev: RawEvent = serde_json::from_str(clean_stdout_json_line(status_raw)).unwrap();
        assert_eq!(status_ev.event_type, "status");
        assert_eq!(status_ev.stage.as_deref(), Some("Converting to MP3 audio..."));
    }

    #[test]
    fn test_downloader_cancel() {
        let downloader = Downloader::new();
        downloader.start_download(DownloadRequest {
            url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ".to_string(),
            output_dir: PathBuf::from("/tmp"),
            title: "Test".to_string(),
            artist: "Test".to_string(),
            album: "".to_string(),
            genre: None,
            cover_mode: "blur_pad".to_string(),
            cover_source: "auto".to_string(),
            cover_focus: None,
            cover_url: None,
            custom_cover: None,
            no_lyrics: false,
            no_auto_lyrics: false,
            lyrics_lang: None,
        }, 1);

        // Give it 150ms to spawn child process
        std::thread::sleep(std::time::Duration::from_millis(150));
        downloader.cancel();

        let start = std::time::Instant::now();
        let mut finished = false;
        while start.elapsed() < std::time::Duration::from_secs(5) {
            if let Ok(event) = downloader.receiver.recv_timeout(std::time::Duration::from_millis(500)) {
                if let DownloadEvent::Error { .. } = event {
                    finished = true;
                    break;
                }
            }
        }
        assert!(finished, "Expected process to terminate on cancel");
    }
}
