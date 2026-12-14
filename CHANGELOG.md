# Changelog

All notable changes to Lyra are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.3.5] - 2026-12-14

### Added

- `LICENSE` (MIT), `SECURITY.md`, and `CODE_OF_CONDUCT.md`.
- Pull request and issue templates, plus Dependabot configuration.
- CI workflow covering the Rust feature matrix, Rust tests, and Python tests.
- One-command installer (`scripts/install.sh`) for prebuilt binaries, with
  SHA-256 verification and `--minimal`, `--dir`, `--version` options.
- `Makefile` shortcuts (`make verify`, `make check`, `make lint`, `make run`)
  and a shared `scripts/check.sh` warning gate used by both CI and `make`.

### Fixed

- Build warnings in both the default and `--no-default-features` configurations.
- YouTube `info` and `get` downloads failing under YouTube SABR by removing the
  hardcoded `android`/`ios`/`web` `player_client` pin; suppress `yt-dlp`
  progress output (`noprogress: True`) and strip `\r` prefixes so JSON progress
  events stream cleanly.
- Download worker JSON stdout error surfacing, Unix process-group cancellation
  (`process_group(0)` + non-blocking reaper), async request sequencing,
  concurrent download guard, and `ImageStageFailed` recovery.
- Download form Lyrics row (`Tab`/`BackTab` trap and `Up` wrap), Cover Preview
  synchronization (`←/→`, local pick, `c`/`Delete`, staging), `youtube` cover
  source handling, remote `blur_pad`/focus processing, and explicit
  `--lyrics-lang` handling.
- Async Lyric Search (`g`) backed by `lrclib.search()` and `song_meta()`, with
  `Esc` cancellation and active-track lyrics protection.
- Modal input priority (`PlaylistIo`, `ThemePicker`, `LyricSearch`),
  `PlaylistIo` centering, Kitty cover overlay hiding behind modals, stateful
  scrolling in `GenrePicker`/`MoveTrack`/`SetCover`, directory-only `DirPicker`,
  and small-terminal popup clamping.
- Filtered selection indexing, `/` search auto-focus, Queue-replace folder
  navigation, Browser `SetCover` APIC replacement and `EditTrack` safe rename
  (including companion `.lrc`), Sleep timer pause guard, 1-song auto-advance,
  mouse seekbar drag bounds, Visualizer idle state, and UTF-8 safe plugin toast
  truncation.

### Changed

- `app/browser_ops` (1.2k lines) is split into focused submodules: caret
  helpers, modal entry points, cover/move filesystem ops, and one file per
  modal's key handler. Behavior is unchanged.
- Built-in plugin identity is now a typed `PluginId` registry: feature gates,
  Plugin Manager metadata, and runtime checks share one source of truth, and
  `App::plugin_enabled` takes a `PluginId` instead of a string.
- Releases now only run for `v*` tags, verify the tag matches
  `MusicPlayer/Cargo.toml`, and run the test suite before publishing.

## [0.3.4] - 2026-11-09

### Added

- Official metadata search (Spotify, MusicBrainz, Deezer, iTunes) with YouTube
  fallback for download resolution.

### Fixed

- Lyrics download and selection fixes.
- Top tab navigation and UI consistency fixes.
