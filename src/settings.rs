use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};

use crate::model::Theme;

#[derive(Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    /// The first successful connection. Older completions start out read.
    pub baseline: Option<u64>,
    /// Only explicit exceptions to the baseline, keyed by thread/turn.
    pub marks: BTreeMap<String, bool>,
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
        if self.historical(at) == read {
            self.marks.remove(id);
        } else {
            self.marks.insert(id.to_owned(), read);
        }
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
    fn preserves_unread_and_theme_across_restarts_without_marking_a_new_turn() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let mut data = Settings::load(&file).unwrap();
        data.baseline = Some(20);
        data.save(&file).unwrap();
        assert!(data.is_read("one/a", 19));
        data.mark("one/a", 19, false);
        data.mark("one/b", 21, true);
        data.theme = Theme::Aurora;
        data.save(&file).unwrap();
        let restored = Settings::load(&file).unwrap();
        assert_eq!(restored, data);
        assert!(!restored.is_read("one/a", 19));
        assert!(restored.is_read("one/b", 21));
        assert!(!restored.is_read("one/c", 22));
        assert_eq!(restored.theme, Theme::Aurora);
        data.mark("one/b", 21, false);
        assert!(!data.marks.contains_key("one/b"));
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
