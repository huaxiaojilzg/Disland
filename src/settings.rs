use crate::diagnostics::Issue;
use crate::language::Language;
use serde::{Deserialize, Deserializer, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Recovery {
    Reset,
    Restored,
    Failed(Issue),
}

#[derive(Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    #[serde(deserialize_with = "load_capture")]
    pub capture: crate::capture::Preferences,
    /// Missing in legacy files. Show only counts until an explicit choice.
    pub show_titles: Option<bool>,
    #[serde(deserialize_with = "load_language")]
    pub language: Language,
    pub hide_tether: bool,
    pub mute_greeting: bool,
    #[serde(deserialize_with = "load_notifications")]
    pub notifications: crate::notifications::Preferences,
    #[serde(deserialize_with = "load_system")]
    pub system: crate::system::Preferences,
    /// The first successful connection. Older completions start out read.
    pub baseline: Option<u64>,
    /// False is an explicit "keep unread" even for a post-install turn.
    pub marks: BTreeMap<String, bool>,
    // Preserve independent preferences from compatible clients on disk.
    // They never enter Board or any diagnostics sent to the WebView.
    #[serde(flatten, deserialize_with = "load_extensions")]
    pub(crate) extensions: BTreeMap<String, serde_json::Value>,
}

fn load_extensions<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<BTreeMap<String, serde_json::Value>, D::Error> {
    let mut fields = BTreeMap::deserialize(input)?;
    fields.remove("theme"); // Retired in 0.2. Never restore old palettes.
    Ok(fields)
}

// A stale locale must not invalidate the other preferences or read markers.
// IPC still deserializes Language strictly.
fn load_language<'de, D: Deserializer<'de>>(input: D) -> Result<Language, D::Error> {
    let value = serde_json::Value::deserialize(input)?;
    Ok(Language::deserialize(value).unwrap_or_default())
}

fn load_capture<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<crate::capture::Preferences, D::Error> {
    let value = serde_json::Value::deserialize(input)?;
    Ok(crate::capture::Preferences::deserialize(value)
        .ok()
        .filter(|options| options.valid())
        .unwrap_or_default())
}

fn load_system<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<crate::system::Preferences, D::Error> {
    let value = serde_json::Value::deserialize(input)?;
    Ok(crate::system::Preferences::deserialize(value).unwrap_or_default())
}

// A broken app filter must never silently opt the user into a wider feed.
fn load_notifications<'de, D: Deserializer<'de>>(
    input: D,
) -> Result<crate::notifications::Preferences, D::Error> {
    let value = serde_json::Value::deserialize(input)?;
    let prefs = crate::notifications::Preferences::deserialize(value).unwrap_or_default();
    if prefs
        .blocked
        .iter()
        .chain(&prefs.allowed)
        .any(|key| key.len() != 64 || !key.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Ok(Default::default());
    }
    Ok(prefs)
}

impl Settings {
    pub fn is_read(&self, id: &str, at: u64) -> bool {
        self.marks
            .get(id)
            .copied()
            .unwrap_or_else(|| self.historical(at))
    }

    fn historical(&self, at: u64) -> bool {
        self.baseline.is_none_or(|start| at < start)
    }

    pub fn mark(&mut self, id: &str, at: u64, read: bool) {
        if self.historical(at) && read {
            self.marks.remove(id);
        } else {
            self.marks.insert(id.to_owned(), read);
        }
    }

    pub fn kept_unread(&self, id: &str) -> bool {
        self.marks.get(id) == Some(&false)
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(bytes) => Self::decode(&bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    fn decode(bytes: &[u8]) -> io::Result<Self> {
        let value: serde_json::Value =
            serde_json::from_slice(bytes).map_err(|_| io::ErrorKind::InvalidData)?;
        if !value.is_object() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        for key in ["version", "schema", "schema_version", "schemaVersion"] {
            if let Some(version) = value.get(key)
                && !matches!(version.as_u64(), Some(0 | 1))
            {
                return Err(io::ErrorKind::Unsupported.into());
            }
        }
        serde_json::from_value(value).map_err(|_| io::ErrorKind::InvalidData.into())
    }

    pub fn unfinished_write(path: &Path) -> bool {
        path.with_extension("json.tmp").try_exists().unwrap_or(true)
    }

    pub fn save_checked(&mut self, path: &Path) -> io::Result<()> {
        self.extensions = Self::load(path)?.extensions;
        self.save(path)
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let next = path.with_extension("json.tmp");
        // Replace a stale temporary file without truncating its link target.
        if next.is_file() {
            fs::remove_file(&next)?;
        }
        let mut writer = fs::File::create_new(&next)?;
        serde_json::to_writer(&mut writer, self)?;
        writer.sync_all()?;
        drop(writer);
        // On Windows std::fs::rename uses MOVEFILE_REPLACE_EXISTING.
        fs::rename(&next, path)
    }

    /// Keep every snapshot, including unparseable originals. Never accept a
    /// backup path from the page, and never overwrite a previous backup.
    fn snapshots(path: &Path) -> io::Result<Vec<(u64, PathBuf)>> {
        let dir = path.with_file_name("backups");
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e),
        };
        let mut snapshots = Vec::new();
        for entry in entries {
            let entry = entry?;
            let name = entry.file_name();
            if let Some(number) = name
                .to_str()
                .and_then(|s| s.strip_prefix("state-"))
                .and_then(|s| s.strip_suffix(".json"))
                .and_then(|s| s.parse::<u64>().ok())
                && entry.file_type()?.is_file()
            {
                snapshots.push((number, entry.path()));
            }
        }
        snapshots.sort_unstable_by_key(|(n, _)| *n);
        Ok(snapshots)
    }

    pub fn has_backup(path: &Path) -> bool {
        Self::snapshots(path).is_ok_and(|s| !s.is_empty())
    }

    pub fn recover(&self, path: &Path, restore: bool) -> io::Result<Self> {
        let snapshots = Self::snapshots(path)?;
        let mut replacement = if restore {
            let mut last_error = io::Error::from(io::ErrorKind::NotFound);
            let mut recovered = None;
            for (_, backup) in snapshots.iter().rev() {
                match fs::read(backup).and_then(|bytes| Self::decode(&bytes)) {
                    Ok(data) => {
                        recovered = Some(data);
                        break;
                    }
                    Err(e) => last_error = e,
                }
            }
            recovered.ok_or(last_error)?
        } else {
            Self::default()
        };
        // A restore must not silently opt into exposing titles.
        replacement.show_titles = Some(false);
        // Never re-enable a global shortcut, Windows notifications or system
        // sensors from a backup, or change the language used to confirm it.
        replacement.language = self.language;
        replacement.capture = self.capture;
        replacement.system = self.system;
        replacement.notifications.clone_from(&self.notifications);
        // Do not resurrect opt-ins from an older backup. Keep only extensions
        // from the currently installed, compatible profile.
        replacement.extensions.clear();
        match fs::read(path) {
            Ok(bytes) => {
                if let Ok(current) = Self::decode(&bytes) {
                    replacement.extensions = current.extensions;
                }
                let dir = path.with_file_name("backups");
                fs::create_dir_all(&dir)?;
                let number = snapshots.last().map_or(0, |(n, _)| *n).saturating_add(1);
                let backup = dir.join(format!("state-{number}.json"));
                let mut copy = fs::File::create_new(&backup)?;
                if let Err(e) = copy.write_all(&bytes).and_then(|()| copy.sync_all()) {
                    drop(copy);
                    let _ = fs::remove_file(backup);
                    return Err(e);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        replacement.save(path)?;
        Ok(replacement)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys_are_opt_in_and_corrupt_capture_settings_are_isolated() {
        for value in [
            serde_json::json!(null),
            serde_json::json!({"delay":4}),
            serde_json::json!({"path":"file"}),
            serde_json::json!({"shortcut":{"key":65,"ctrl":false,"alt":false,"shift":true}}),
            serde_json::json!({"shortcut":{"key":123,"ctrl":true,"alt":false,"shift":true}}),
        ] {
            let settings: Settings = serde_json::from_value(serde_json::json!({
                "language":"en","marks":{"demo":true},"system":{"volume":true},"capture":value
            }))
            .unwrap();
            assert_eq!(settings.capture, Default::default());
            assert!(settings.system.volume && settings.marks["demo"]);
            assert_eq!(settings.language, Language::English);
        }
        let old: Settings = serde_json::from_str("{}").unwrap();
        assert!(old.capture.shortcut.is_none() && old.capture.exclude_history);
    }

    #[test]
    fn invalid_notification_preferences_preserve_tasks_and_fail_closed() {
        for value in [
            serde_json::json!(null),
            serde_json::json!({"enabled":true,"preview":"unknown"}),
            serde_json::json!({"enabled":true,"blocked":["bad filter"]}),
        ] {
            let settings: Settings = serde_json::from_value(serde_json::json!({
                "marks":{"demo":false}, "baseline":42, "language":"en", "notifications":value
            }))
            .unwrap();
            assert_eq!(settings.notifications, Default::default());
            assert!(settings.kept_unread("demo"));
            assert_eq!(settings.baseline, Some(42));
            assert_eq!(settings.language, Language::English);
        }
        let key = "b".repeat(64);
        let mut settings = Settings::default();
        settings.notifications.enabled = true;
        settings.notifications.set_source(key.clone(), false);
        let restored: Settings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(settings, restored);
        assert!(!restored.notifications.accepts(&key));
    }

    #[test]
    fn preserves_unread_and_preferences_across_restarts_without_marking_a_new_turn() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let mut data = Settings::load(&file).unwrap();
        data.baseline = Some(20);
        data.save(&file).unwrap();
        assert!(data.is_read("one/a", 19));
        data.mark("one/a", 19, false);
        data.mark("one/b", 21, true);
        data.hide_tether = true;
        data.save(&file).unwrap();
        let restored = Settings::load(&file).unwrap();
        assert_eq!(restored, data);
        assert!(!restored.is_read("one/a", 19));
        assert!(restored.is_read("one/b", 21));
        assert!(!restored.is_read("one/c", 22));
        assert!(restored.hide_tether);
        data.mark("one/b", 21, false);
        assert!(data.kept_unread("one/b"));
    }

    #[test]
    fn previous_theme_names_do_not_reset_read_state_or_cat_preferences() {
        for name in ["obsidian", "cloud", "aurora", "dusk", "neko"] {
            let old = serde_json::json!({
                "theme": name, "baseline": 10, "marks": {"old/a": false, "new/b": true},
                "hide_tether": true, "mute_greeting": true
            });
            let settings: Settings = serde_json::from_value(old).unwrap();
            assert!(settings.hide_tether && settings.mute_greeting);
            assert_eq!(settings.baseline, Some(10));
            assert!(settings.kept_unread("old/a") && settings.is_read("new/b", 15));
            assert!(
                serde_json::to_value(&settings)
                    .unwrap()
                    .get("theme")
                    .is_none()
            );
        }
    }

    #[test]
    fn old_or_unsupported_language_settings_keep_the_rest_of_the_profile() {
        for json in [
            r#"{"baseline":4,"marks":{"a/b":false}}"#,
            r#"{"language":"fr","baseline":4,"marks":{"a/b":false}}"#,
            r#"{"language":null,"baseline":4,"marks":{"a/b":false}}"#,
        ] {
            let data: Settings = serde_json::from_str(json).unwrap();
            assert_eq!(data.language, Language::System);
            assert_eq!(data.baseline, Some(4));
            assert!(data.kept_unread("a/b"));
        }
    }

    #[test]
    fn older_profiles_do_not_start_hardware_sensors_or_lose_notification_choices() {
        for input in [
            r#"{"notifications":{"seconds":6}}"#,
            r#"{"notifications":{"seconds":6},"system":{"microphone":"enabled"}}"#,
        ] {
            let mut settings: Settings = serde_json::from_str(input).unwrap();
            assert_eq!(settings.notifications.seconds, 6);
            assert!(!settings.system.active());
            settings.system.volume = true;
            let saved = serde_json::to_vec(&settings).unwrap();
            let restored: Settings = serde_json::from_slice(&saved).unwrap();
            assert_eq!(settings, restored);
            assert!(!restored.system.microphone);
            assert!(!restored.notifications.enabled);
        }
    }

    #[test]
    fn missing_and_broken_state_differ() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state.json");
        assert_eq!(Settings::load(&file).unwrap(), Settings::default());
        fs::write(&file, "{").unwrap();
        assert!(Settings::load(&file).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"{");
    }

    #[test]
    fn backup_must_succeed_before_reset_and_restore_does_not_expose_titles() {
        let dir = tempfile::tempdir().unwrap();
        let state = dir.path().join("state.json");
        let mut original = Settings {
            baseline: Some(25),
            show_titles: Some(true),
            ..Default::default()
        };
        original.mark("chat/one", 4, false);
        original.save(&state).unwrap();
        let backups = dir.path().join("backups");
        fs::write(&backups, "blocked").unwrap();
        assert!(original.recover(&state, false).is_err());
        assert_eq!(Settings::load(&state).unwrap(), original);
        fs::remove_file(&backups).unwrap();
        let reset = original.recover(&state, false).unwrap();
        assert!(reset.marks.is_empty());
        assert_eq!(
            Settings::load(&backups.join("state-1.json")).unwrap(),
            original
        );
        let restored = original.recover(&state, true).unwrap();
        original.show_titles = Some(false);
        assert_eq!(restored, original);
        assert_eq!(
            Settings::load(&backups.join("state-2.json")).unwrap(),
            reset
        );
        assert_eq!(Settings::load(&state).unwrap(), restored);
    }

    #[test]
    fn storage_failures_have_actionable_codes_without_the_original_error_message() {
        for (kind, issue) in [
            (io::ErrorKind::StorageFull, Issue::Full),
            (io::ErrorKind::PermissionDenied, Issue::Denied),
            (io::ErrorKind::ReadOnlyFilesystem, Issue::Denied),
            (io::ErrorKind::InvalidData, Issue::Damaged),
        ] {
            let error = io::Error::new(kind, "private file path");
            assert_eq!(Issue::from(&error), issue);
            assert!(!serde_json::to_string(&issue).unwrap().contains("private"));
        }
    }
}
