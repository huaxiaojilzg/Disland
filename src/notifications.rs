//! In-memory notification state. Only preferences are persisted.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub enabled: bool,
    pub preview: bool,
    pub follow_quiet: bool,
    pub merge: bool,
    pub seconds: u8,
    pub whitelist: bool,
    pub blocked: BTreeSet<String>,
    pub allowed: BTreeSet<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            enabled: false,
            preview: false,
            follow_quiet: true,
            merge: true,
            seconds: 4,
            whitelist: false,
            blocked: BTreeSet::new(),
            allowed: BTreeSet::new(),
        }
    }
}

impl Preferences {
    pub fn accepts(&self, key: &str) -> bool {
        if self.whitelist {
            self.allowed.contains(key)
        } else {
            !self.blocked.contains(key)
        }
    }

    pub fn set_source(&mut self, key: String, on: bool) {
        let list = if self.whitelist {
            &mut self.allowed
        } else {
            &mut self.blocked
        };
        if on == self.whitelist {
            list.insert(key);
        } else {
            list.remove(&key);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Source {
    pub name: String,
    pub icon: Option<String>,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    #[serde(skip)]
    pub id: u32,
    pub key: String,
    pub source: String,
    pub at: i64,
    pub title: String,
    pub body: String,
    pub version: u64,
    pub unread: bool,
}

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize)]
pub struct Inbox {
    pub sources: BTreeMap<String, Source>,
    pub items: Vec<Item>,
    #[serde(skip)]
    generation: u64,
}

impl Inbox {
    /// Current notifications are a snapshot, not an append-only event stream.
    /// Preserve read state only for the same sender, system id and creation time.
    /// A new subscription or recovery never replays old messages.
    pub fn sync(&mut self, mut next: Self, baseline: bool) -> Vec<String> {
        let previous: BTreeMap<_, _> = self.items.iter().map(|n| (&n.key, n)).collect();
        next.generation = self.generation + 1;
        next.items
            .sort_unstable_by(|a, b| b.at.cmp(&a.at).then_with(|| b.key.cmp(&a.key)));
        next.items.dedup_by(|a, b| a.key == b.key);
        let mut arrivals = Vec::new();
        for row in &mut next.items {
            // A toast can change in place. Bind confirmation to the text that
            // was displayed without echoing private text over the IPC channel.
            row.version = next.generation;
            row.unread = match previous.get(&row.key) {
                Some(old) => {
                    if old.title == row.title && old.body == row.body {
                        row.version = old.version;
                    }
                    old.unread
                }
                None if baseline => false,
                None => {
                    arrivals.push(row.key.clone());
                    true
                }
            };
        }
        *self = next;
        arrivals
    }

    pub fn read(&mut self, key: Option<&str>) {
        for item in &mut self.items {
            if key.is_none_or(|k| k == item.key) {
                item.unread = false;
            }
        }
    }

    pub fn filter(&mut self, prefs: &Preferences) {
        for (key, source) in &mut self.sources {
            source.on = prefs.accepts(key);
        }
        self.items.retain(|item| prefs.accepts(&item.source));
        if !prefs.preview {
            for item in &mut self.items {
                item.title = String::new();
                item.body = String::new();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(keys: &[&str]) -> Inbox {
        Inbox {
            sources: BTreeMap::from([(
                "a".into(),
                Source {
                    name: "Mail".into(),
                    icon: None,
                    on: true,
                },
            )]),
            items: keys
                .iter()
                .map(|&key| Item {
                    id: 1,
                    key: key.into(),
                    source: "a".into(),
                    at: 0,
                    title: "sample".into(),
                    body: "message".into(),
                    version: 0,
                    unread: true,
                })
                .collect(),
            ..Inbox::default()
        }
    }

    #[test]
    fn confirmation_versions_follow_text_even_when_rows_reorder() {
        let mut inbox = Inbox::default();
        inbox.sync(sample(&["a"]), true);
        let first = inbox.items[0].version;
        inbox.sync(sample(&["b", "a"]), false);
        assert_eq!(inbox.items[1].version, first);
        let mut next = sample(&["a"]);
        next.items[0].body.push_str(" updated");
        inbox.sync(next, false);
        assert_ne!(inbox.items[0].version, first);
        assert!(!inbox.items[0].unread);
        inbox.sync(Inbox::default(), false);
        inbox.sync(sample(&["a"]), false);
        assert_ne!(inbox.items[0].version, first);
    }

    #[test]
    fn baseline_delta_duplicates_read_and_removal() {
        let mut inbox = Inbox::default();
        assert!(inbox.sync(sample(&["a1"]), true).is_empty());
        assert!(!inbox.items[0].unread);
        assert_eq!(inbox.sync(sample(&["a2", "a2", "a1"]), false), ["a2"]);
        assert_eq!(inbox.items.len(), 2);
        assert!(inbox.items[0].unread);
        inbox.read(Some("a1"));
        assert!(inbox.items[0].unread);
        inbox.read(Some("a2"));
        assert!(inbox.sync(sample(&["a2"]), false).is_empty());
        assert_eq!(inbox.items.len(), 1);
        assert!(!inbox.items[0].unread);
        assert_eq!(inbox.sync(sample(&["a3"]), false), ["a3"]);
        assert!(inbox.sync(sample(&["a3", "a4"]), true).is_empty());
        assert!(!inbox.items[0].unread && inbox.items[1].unread);
        inbox.read(None);
        assert!(inbox.items.iter().all(|item| !item.unread));
        inbox.sync(Inbox::default(), false);
        assert!(inbox.items.is_empty() && inbox.sources.is_empty());
    }

    #[test]
    fn defaults_are_private_and_switching_filters_scrubs_the_bridge() {
        let mut options: Preferences = serde_json::from_str("{}").unwrap();
        assert!(!options.enabled && !options.preview && options.follow_quiet);
        let mut inbox = sample(&["1"]);
        inbox.filter(&options);
        let json = serde_json::to_string(&inbox).unwrap();
        assert!(!json.contains("sample") && !json.contains("message"));
        options.set_source("a".into(), false);
        inbox.filter(&options);
        assert!(inbox.items.is_empty() && !inbox.sources["a"].on);
        options.whitelist = true;
        assert!(!options.accepts("new"));
        options.set_source("a".into(), true);
        assert!(options.accepts("a"));
        options.whitelist = false;
        assert!(!options.accepts("a") && options.accepts("new"));
        let saved = serde_json::to_string(&options).unwrap();
        assert!(!saved.contains("Mail") && !saved.contains("message"));
    }
}
