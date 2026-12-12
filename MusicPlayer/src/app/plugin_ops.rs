use std::path::PathBuf;
use crate::browser::FileBrowser;
use crate::plugin::PluginId;
use super::App;

/// Search result-count presets for the Plugins settings row.
#[cfg(feature = "download")]
pub const SEARCH_LIMIT_PRESETS: [usize; 5] = [5, 10, 15, 25, 50];

impl App {
    /// Total selectable items in the main Plugin Manager view:
    /// (Installed plugins + Configurable paths [+ Download settings]
    /// + 1 Download Plugin button)
    pub fn total_plugin_items(&self) -> usize {
        #[cfg(feature = "download")]
        {
            self.plugins.len() + self.config_paths.len() + 1 + 1
        }
        #[cfg(not(feature = "download"))]
        {
            self.plugins.len() + self.config_paths.len() + 1
        }
    }

    /// Index of the "Search Result Limit" settings row, right after
    /// the configurable paths and before the store button.
    /// Only meaningful with the `download` feature (the row is hidden
    /// otherwise, and the store button takes its index).
    #[cfg(feature = "download")]
    pub fn search_limit_row_idx(&self) -> usize {
        self.plugins.len() + self.config_paths.len()
    }

    #[cfg(feature = "download")]
    pub fn is_search_limit_row(&self) -> bool {
        self.plugin_selected == self.search_limit_row_idx()
    }

    /// Runtime state of a plugin: enabled flag AND not removed.
    /// This is the single source of truth every feature gate must use —
    /// no recompile needed, toggling here takes effect immediately.
    /// Takes a typed [`PluginId`] so a typo cannot silently disable a plugin.
    pub fn plugin_enabled(&self, id: PluginId) -> bool {
        self.plugins
            .iter()
            .find(|p| p.id == id.as_str())
            .is_some_and(|p| p.enabled && !p.is_removed)
    }

    /// Re-derives mirrored runtime flags from plugin states.
    /// Call after any toggle/remove/restore (passing `Some(id)` for the
    /// plugin that changed) and at startup (passing `None`).
    pub fn sync_plugin_runtime_flags(&mut self, changed_plugin: Option<PluginId>) {
        self.notifications_enabled = self.plugin_enabled(PluginId::Notify);
        if changed_plugin.is_none() || changed_plugin == Some(PluginId::Visualizer) {
            self.visualizer = self.plugin_enabled(PluginId::Visualizer);
        }
        if !self.plugin_enabled(PluginId::Lyrics) {
            self.show_lyrics = false;
        } else if changed_plugin.is_none() || changed_plugin == Some(PluginId::Lyrics) {
            self.show_lyrics = true;
        }
        // A disabled genre plugin must not keep filtering the library.
        if !self.plugin_enabled(PluginId::Genre) {
            #[cfg(feature = "genre")]
            {
                self.genre_filters.clear();
                self.genre_picker = None;
                self.genre_tagger = None;
            }
        }
    }

    /// Toggles enable/disable of the selected plugin, or triggers path edit, or opens the store.
    pub fn toggle_selected_plugin(&mut self) {
        let n_plugins = self.plugins.len();
        let n_paths = self.config_paths.len();
        #[cfg(feature = "download")]
        let on_settings_row = self.is_search_limit_row();
        #[cfg(not(feature = "download"))]
        let on_settings_row = false;

        if self.plugin_selected < n_plugins {
            let p = &mut self.plugins[self.plugin_selected];
            if p.is_removed {
                let name = p.name.clone();
                self.set_toast(format!("Plugin '{name}' is removed. Press 'r' to restore."));
                return;
            } else {
                p.enabled = !p.enabled;
                let name = p.name.clone();
                let status = if p.enabled { "Enabled" } else { "Disabled" };
                self.set_toast(format!("Plugin '{name}': {status}"));
            }
            let changed_id = self.plugins[self.plugin_selected].plugin_id();
            // Disabled plugins take effect immediately — no recompile needed.
            if let Some(id) = changed_id {
                self.sync_plugin_runtime_flags(Some(id));
            }
            let _ = crate::plugin::ManagedPlugin::save_plugins(&self.plugins);
        } else if self.plugin_selected < n_plugins + n_paths {
            let path_idx = self.plugin_selected - n_plugins;
            self.start_editing_path(path_idx);
        } else if on_settings_row {
            // Settings row: Enter/Space steps to the next preset.
            #[cfg(feature = "download")]
            self.cycle_search_limit_setting(1);
        } else {
            // Option "Download Plugin"
            self.show_plugin_store = true;
            self.store_selected = 0;
            self.set_toast("Opened Plugin Store (UI Preview)".to_string());
        }
    }

    /// Cycles the persisted search result limit through the
    /// presets (`dir`: +1 forward, -1 backward). Shared by the Plugins
    /// settings row and the Extensions `E` key.
    #[cfg(feature = "download")]
    pub fn cycle_search_limit_setting(&mut self, dir: i32) {
        let cur = self.download.search_limit;
        let pos = SEARCH_LIMIT_PRESETS.iter().position(|&p| p == cur);
        let next = match pos {
            Some(i) => {
                let len = SEARCH_LIMIT_PRESETS.len() as i32;
                SEARCH_LIMIT_PRESETS[((i as i32 + dir).rem_euclid(len)) as usize]
            }
            // Custom value from config: snap to nearest preset in `dir`.
            None => {
                if dir >= 0 {
                    SEARCH_LIMIT_PRESETS.iter().find(|&&p| p > cur).copied().unwrap_or(SEARCH_LIMIT_PRESETS[0])
                } else {
                    SEARCH_LIMIT_PRESETS.iter().rev().find(|&&p| p < cur).copied().unwrap_or(SEARCH_LIMIT_PRESETS[SEARCH_LIMIT_PRESETS.len() - 1])
                }
            }
        };
        self.download.search_limit = next;
        let _ = crate::config::Config::save_setting("search_limit", &next.to_string());
        self.set_toast(format!("Search result limit: {next} (saved)"));
    }

    /// Removes (uninstalls / deactivates) the selected plugin from active configuration
    pub fn remove_selected_plugin(&mut self) {
        if self.plugin_selected < self.plugins.len() {
            let p = &self.plugins[self.plugin_selected];
            if !p.is_builtin {
                let id = p.id.clone();
                let name = p.name.clone();
                self.plugins.remove(self.plugin_selected);
                // Also wipe the downloaded files (best effort).
                if let Some(root) = self.community_root() {
                    crate::plugin_dl::uninstall(&id, &root);
                }
                if let Some(sp) = self.downloadable_plugins.iter_mut().find(|item| item.id == id) {
                    sp.is_installed = false;
                }
                let total = self.total_plugin_items();
                if self.plugin_selected >= total {
                    self.plugin_selected = total.saturating_sub(1);
                }
                self.set_toast(format!("Uninstalled & permanently removed '{name}'"));
                let _ = crate::plugin::ManagedPlugin::save_plugins(&self.plugins);
                return;
            }
            let p_mut = &mut self.plugins[self.plugin_selected];
            p_mut.is_removed = true;
            p_mut.enabled = false;
            let name = p_mut.name.clone();
            if let Some(id) = p_mut.plugin_id() {
                self.sync_plugin_runtime_flags(Some(id));
            }
            let _ = crate::plugin::ManagedPlugin::save_plugins(&self.plugins);
            self.set_toast(format!("Removed plugin: {name} (press 'r' to restore)"));
        } else {
            self.set_toast("Paths, settings and store cannot be removed".to_string());
        }
    }

    /// Restores a removed plugin
    pub fn restore_selected_plugin(&mut self) {
        if self.plugin_selected < self.plugins.len() {
            let p = &mut self.plugins[self.plugin_selected];
            p.is_removed = false;
            p.enabled = true;
            let name = p.name.clone();
            if let Some(id) = p.plugin_id() {
                self.sync_plugin_runtime_flags(Some(id));
            }
            let _ = crate::plugin::ManagedPlugin::save_plugins(&self.plugins);
            self.set_toast(format!("Restored plugin: {name}"));
        }
    }

    /// Starts interactive editing of the currently selected configuration path
    pub fn start_editing_selected_path(&mut self) {
        let n_plugins = self.plugins.len();
        let n_paths = self.config_paths.len();
        if self.plugin_selected >= n_plugins && self.plugin_selected < n_plugins + n_paths {
            let path_idx = self.plugin_selected - n_plugins;
            self.start_editing_path(path_idx);
        } else {
            self.set_toast("Navigate to a path item to edit (press j/k then 'e')".to_string());
        }
    }

    /// Starts interactive editing of a configuration path
    pub fn start_editing_path(&mut self, path_idx: usize) {
        if let Some(item) = self.config_paths.get(path_idx) {
            self.editing_path_index = Some(path_idx);
            self.editing_path_input = item.path.clone();
            self.set_toast(format!("Editing {}: Type new path, Enter to save, Esc to cancel", item.label));
        }
    }

    /// Confirms and saves the edited configuration path
    pub fn confirm_editing_path(&mut self) {
        if let Some(idx) = self.editing_path_index.take() {
            let new_path = self.editing_path_input.trim().to_string();
            if !new_path.is_empty() {
                if let Some(item) = self.config_paths.get_mut(idx) {
                    item.path = new_path.clone();
                    let label = item.label.clone();
                    let home = std::env::var("HOME").unwrap_or_default();
                    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
                    let expanded = crate::config::expand_path(&new_path, &home, &cwd);

                    if item.id == "music_folder" {
                        self.music_folder = expanded.clone();
                        self.browser = FileBrowser::new(&expanded);
                        self.playlist = crate::playlist::Playlist::new(&expanded);
                        let _ = crate::config::Config::save_setting("music_folder", &new_path);
                    } else if item.id == "download_dir" {
                        #[cfg(feature = "download")]
                        {
                            self.download.form_dir = expanded;
                        }
                        let _ = crate::config::Config::save_setting("download_dir", &new_path);
                    }
                    self.set_toast(format!("Updated {label} to: {new_path}"));
                }
            } else {
                self.set_toast("Path cannot be empty. Edit cancelled.".to_string());
            }
        }
    }

    /// Cancels editing the configuration path
    pub fn cancel_editing_path(&mut self) {
        if self.editing_path_index.take().is_some() {
            self.editing_path_input.clear();
            self.set_toast("Path edit cancelled".to_string());
        }
    }

    /// Data root for community plugins (test override wins).
    pub fn community_root(&self) -> Option<PathBuf> {
        self.plugin_data_root
            .clone()
            .or_else(crate::plugin::DownloadablePlugin::data_root)
    }

    /// Drains background installer events (called every main-loop tick).
    pub fn check_plugin_downloads(&mut self) {
        while let Ok(ev) = self.plugin_dl_rx.try_recv() {
            match ev {
                crate::plugin_dl::InstallEvent::Progress { id: _, message } => {
                    self.set_toast(message);
                }
                crate::plugin_dl::InstallEvent::Done { id, name } => {
                    self.plugin_dl_active = None;
                    if let Some(item) = self.downloadable_plugins.iter_mut().find(|p| p.id == id) {
                        item.is_installed = true;
                        if !self.plugins.iter().any(|p| p.id == id) {
                            self.plugins.push(crate::plugin::ManagedPlugin {
                                id: id.clone(),
                                name: name.clone(),
                                version: item.version.clone(),
                                description: item.description.clone(),
                                enabled: true,
                                is_removed: false,
                                is_builtin: false,
                            });
                            let _ = crate::plugin::ManagedPlugin::save_plugins(&self.plugins);
                        }
                    }
                    self.set_toast(format!("Downloaded & installed '{name}'!"));
                }
                crate::plugin_dl::InstallEvent::Failed { id: _, message } => {
                    self.plugin_dl_active = None;
                    self.set_toast(format!("Install failed: {message}"));
                }
            }
        }
    }

    /// In Plugin Store: really installs the selected community plugin.
    /// Version-gated, hashed, and downloaded on a background thread —
    /// the entry lands in `<data>/plugins/<id>/plugin.py`.
    pub fn install_store_plugin(&mut self) {
        let Some(item) = self.downloadable_plugins.get(self.store_selected).cloned() else {
            return;
        };
        if item.version.contains("Coming Soon") {
            self.set_toast(format!("'{}' is coming soon — not installable yet", item.name));
            return;
        }
        if item.is_installed {
            self.set_toast(format!("'{}' is already installed", item.name));
            return;
        }
        if let Some(active) = &self.plugin_dl_active {
            self.set_toast(format!("Already downloading '{active}' — wait for it to finish"));
            return;
        }
        if let Err(e) = crate::plugin::check_min_version(&item.min_version) {
            self.set_toast(format!("Cannot install '{}': {e}", item.name));
            return;
        }
        let Some(root) = self.community_root() else {
            self.set_toast("Cannot install: no data directory (HOME unset)".to_string());
            return;
        };
        // Fail fast when there is provably nothing to fetch: no URL and no
        // local entry dir (e.g. release tarball without the source tree).
        if item.url.trim().is_empty() {
            let has_local = crate::plugin_dl::plugin_entry_path(&item).is_some();
            if !has_local {
                self.set_toast(format!(
                    "'{}' has no download url and is not bundled with this install; update lyra or add the source manually",
                    item.name
                ));
                return;
            }
        }
        let tx = self.plugin_dl_tx.clone();
        self.plugin_dl_active = Some(item.id.clone());
        self.set_toast(format!("Downloading '{}' ...", item.name));
        std::thread::spawn(move || {
            let id = item.id.clone();
            let name = item.name.clone();
            match crate::plugin_dl::install_blocking(&item, &root, Some(tx.clone())) {
                Ok(_) => {
                    let _ = tx.send(crate::plugin_dl::InstallEvent::Done { id, name });
                }
                Err(message) => {
                    let _ = tx.send(crate::plugin_dl::InstallEvent::Failed { id, message });
                }
            }
        });
    }

    /// In Plugin Store (`x`): executes an installed plugin with a `list`
    /// probe payload and shows its reply. Plugins should answer `list`
    /// with their capabilities (see template_plugin).
    pub fn run_store_plugin(&mut self) {
        let Some(item) = self.downloadable_plugins.get(self.store_selected).cloned() else {
            return;
        };
        if !item.is_installed {
            self.set_toast(format!("'{}' is not installed — press Enter to install", item.name));
            return;
        }
        let Some(root) = self.community_root() else {
            self.set_toast("Cannot run: no data directory (HOME unset)".to_string());
            return;
        };
        // Installed files win; fall back to a repo-checkout entry dir.
        let dir = {
            let d = root.join(&item.id);
            if d.join("plugin.py").is_file() {
                d
            } else {
                match crate::plugin_dl::plugin_entry_path(&item) {
                    Some(e) => e,
                    None => {
                        self.set_toast(format!("'{}' files not found; reinstall it", item.name));
                        return;
                    }
                }
            }
        };
        match crate::plugin_dl::run_community_plugin(&item.id, &dir, r#"{"action":"list"}"#) {
            Ok(v) => {
                let status = v.get("status").and_then(|s| s.as_str()).unwrap_or("?");
                let msg = v.get("message").and_then(|s| s.as_str()).unwrap_or("");
                self.set_toast(format_plugin_run_toast(&item.name, status, msg));
            }
            Err(e) => self.set_toast(format!("Run failed: {e}")),
        }
    }

    /// Adjusts the selected setting in the Plugins view:
    /// plugins toggle, the Search Limit row steps presets, paths open edit.
    pub fn adjust_selected_plugin(&mut self, increase: bool) {
        #[cfg(not(feature = "download"))]
        let _ = increase;
        #[cfg(feature = "download")]
        let on_settings_row = self.is_search_limit_row();
        #[cfg(not(feature = "download"))]
        let on_settings_row = false;
        if self.plugin_selected < self.plugins.len() {
            if !self.plugins[self.plugin_selected].is_removed {
                self.toggle_selected_plugin();
            }
        } else if on_settings_row {
            #[cfg(feature = "download")]
            self.cycle_search_limit_setting(if increase { 1 } else { -1 });
        } else {
            self.toggle_selected_plugin();
        }
    }

    /// Drains background updater events (called every main-loop tick).
    #[cfg(feature = "update")]
    pub fn check_update_events(&mut self) {
        use crate::update::UpdateEvent;
        while let Ok(event) = self.update_rx.try_recv() {
            match event {
                UpdateEvent::Checked(Ok(Some(manifest))) => {
                    let version = manifest.version.trim_start_matches('v').to_string();
                    self.update_available = Some(manifest);
                    self.set_toast(format!(
                        "Update v{version} available — press U in Plugins or run 'lyra --update'"
                    ));
                }
                UpdateEvent::Checked(Ok(None)) => {
                    self.update_available = None;
                }
                UpdateEvent::Checked(Err(_)) => {
                    // Network failures are silent unless the user asked
                    // explicitly (CLI reports them).
                }
                UpdateEvent::Installed(Ok(version)) => {
                    self.update_busy = false;
                    self.update_available = None;
                    self.set_toast(format!(
                        "Updated to v{version} — restart Lyra to apply"
                    ));
                }
                UpdateEvent::Installed(Err(message)) => {
                    self.update_busy = false;
                    self.set_toast(format!("Update failed: {message}"));
                }
            }
        }
    }

    /// `U` in the Plugins view: check now, or install the known update.
    #[cfg(feature = "update")]
    pub fn start_update_install(&mut self) {
        if !crate::update::is_enabled() {
            self.set_toast(
                "Updater is disabled (enable the 'Update' plugin in [5] Plugins)".to_string(),
            );
            return;
        }
        if self.update_busy {
            self.set_toast("An update is already in progress".to_string());
            return;
        }
        if let Some(manifest) = self.update_available.clone() {
            let version = manifest.version.trim_start_matches('v').to_string();
            self.update_busy = true;
            self.set_toast(format!("Installing Lyra v{version}..."));
            crate::update::spawn_install(self.update_tx.clone(), manifest);
        } else {
            self.set_toast("Checking for updates...".to_string());
            crate::update::spawn_check(self.update_tx.clone(), true);
        }
    }
}

fn format_plugin_run_toast(name: &str, status: &str, msg: &str) -> String {
    let text = format!("'{name}': {status} — {msg}");
    // Toasts are one line; keep them readable.
    crate::ui::playlist::truncate_ellipsis(&text, 110)
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_width::UnicodeWidthStr;

    #[test]
    fn test_format_plugin_run_toast_utf8_no_panic() {
        for pad in ["", "a", "ab"] {
            let msg = format!(
                "Tiếng Việt có dấu rất dài để kiểm tra cắt chuỗi an toàn: {pad}{}",
                "ế".repeat(40)
            );
            assert!(msg.len() > 150);
            let out = format_plugin_run_toast("vn-plugin", "ok", &msg);
            assert!(std::str::from_utf8(out.as_bytes()).is_ok());
            assert!(UnicodeWidthStr::width(out.as_str()) <= 110);
            assert!(out.ends_with('…'));
        }
    }
}
