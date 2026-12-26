use crate::language::Language;
use serde::{Deserialize, Deserializer, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};

#[derive(Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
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
}

// A stale locale must not invalidate the other preferences or read markers.
// IPC still deserializes Language strictly.
fn load_language<'de, D: Deserializer<'de>>(input: D) -> Result<Language, D::Error> {
    let value = serde_json::Value::deserialize(input)?;
    Ok(Language::deserialize(value).unwrap_or_default())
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
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let next = path.with_extension("json.tmp");
        let mut writer = fs::File::create(&next)?;
        serde_json::to_writer(&mut writer, self)?;
        writer.sync_all()?;
        drop(writer);
        // On Windows std::fs::rename uses MOVEFILE_REPLACE_EXISTING.
        fs::rename(&next, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
