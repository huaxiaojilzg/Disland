//! Decode the small subset of the local rollout format used by Disland.
//! Serde skips prompts, messages, tool parameters and results.
use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    diagnostics::Records,
    model::{Activity, Phase},
};

pub fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

#[derive(Deserialize)]
struct IndexEntry {
    id: String,
    thread_name: String,
}

pub fn name(line: &[u8]) -> Option<(String, String)> {
    let entry = serde_json::from_slice::<IndexEntry>(line).ok()?;
    if !valid_id(&entry.id) {
        return None;
    }
    let title = entry
        .thread_name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let title = title
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(512)
        .collect();
    Some((entry.id, title))
}

#[derive(Deserialize)]
struct Envelope<T> {
    #[serde(rename = "type")]
    tag: String,
    timestamp: Option<String>,
    payload: T,
}

#[derive(Deserialize)]
struct Meta {
    id: String,
    source: Option<serde_json::Value>,
    thread_source: Option<serde_json::Value>,
    agent_role: Option<String>,
}

/// An explicit skip is distinct from a malformed or unsupported file.
pub enum Session {
    User(String),
    Skip,
    Unknown,
}

pub fn session(line: &[u8]) -> Session {
    let Ok(header) = serde_json::from_slice::<Envelope<Meta>>(line) else {
        return Session::Unknown;
    };
    let meta = header.payload;
    if header.tag != "session_meta" || !valid_id(&meta.id) {
        return Session::Unknown;
    }
    let child = |v: &serde_json::Value| {
        v.get("subagent").is_some()
            || v.get("subAgent").is_some()
            || matches!(
                v.as_str(),
                Some("subagent" | "subAgent" | "agent" | "review" | "memory_consolidation")
            )
    };
    if meta.agent_role.is_some()
        || meta.source.as_ref().is_some_and(child)
        || meta.thread_source.as_ref().is_some_and(child)
    {
        Session::Skip
    } else {
        Session::User(meta.id)
    }
}

#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "type")]
    tag: String,
    turn_id: Option<String>,
    started_at: Option<u64>,
    completed_at: Option<u64>,
    duration_ms: Option<u64>,
    #[serde(default)]
    status: EndState,
    item: Option<TypeTag>,
}

#[derive(Deserialize)]
struct TypeTag {
    #[serde(rename = "type")]
    tag: String,
}

// Older completion events omit status. An explicit but unrecognized
// value (including null or a new object format) is not evidence of success.
#[derive(Default, Deserialize)]
#[serde(untagged)]
enum EndState {
    Label(String),
    Other(serde::de::IgnoredAny),
    #[default]
    #[serde(skip)]
    Omitted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    pub id: String,
    pub phase: Phase,
    pub at: u64,
    pub last_event: u64,
    pub activity: Option<Activity>,
    pub duration_ms: Option<u64>,
}

enum Event {
    Status(Turn),
    Activity {
        id: String,
        activity: Option<Activity>,
        at: Option<u64>,
    },
    Unknown {
        id: String,
        at: Option<u64>,
    },
    Ignored,
    Malformed,
}

fn lifecycle(tag: &str) -> bool {
    (tag.starts_with("task_") || tag.starts_with("turn_"))
        && !matches!(tag, "turn_diff" | "turn_context" | "turn_plan_updated")
}

fn decode(line: &[u8]) -> Event {
    // Non-event envelopes have different payload shapes, including strings
    // and arrays. A valid unrelated record must not trip the format alarm.
    let msg = match serde_json::from_slice::<Envelope<Payload>>(line) {
        Ok(msg) if msg.tag == "event_msg" => msg,
        Ok(_) => return Event::Ignored,
        Err(_) => {
            return match serde_json::from_slice::<Envelope<serde::de::IgnoredAny>>(line) {
                Ok(msg) if msg.tag != "event_msg" => Event::Ignored,
                // Unrelated message types can reuse fields such as "item"
                // with a different schema. Inspect the tag before counting a
                // type error as a broken task or activity record.
                Ok(_)
                    if serde_json::from_slice::<Envelope<TypeTag>>(line).is_ok_and(|m| {
                        let name = m.payload.tag.as_str();
                        !lifecycle(name) && !matches!(name, "item_started" | "item_completed")
                    }) =>
                {
                    Event::Ignored
                }
                _ => Event::Malformed,
            };
        }
    };
    let payload = msg.payload;
    let tag = payload.tag.as_str();
    let lifecycle = lifecycle(tag);
    let Some(id) = payload.turn_id.filter(|id| valid_id(id)) else {
        return if lifecycle {
            Event::Malformed
        } else {
            Event::Ignored
        };
    };
    let numeric = if matches!(tag, "task_started" | "turn_started") {
        payload.started_at
    } else {
        payload.completed_at.or(payload.started_at)
    };
    let at = msg
        .timestamp
        .as_ref()
        .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
        .and_then(|t| u64::try_from(t.unix_timestamp_nanos() / 1_000_000).ok())
        .or_else(|| numeric.map(|n| if n < 100_000_000_000 { n * 1000 } else { n }));
    let phase = match tag {
        "task_started" | "turn_started" => Phase::Running,
        "turn_aborted" | "task_aborted" | "turn_interrupted" | "task_interrupted" => {
            Phase::Interrupted
        }
        "turn_failed" | "task_failed" => Phase::Failed,
        "task_complete" | "turn_completed" | "task_completed" => match payload.status {
            EndState::Omitted => Phase::Completed,
            EndState::Other(_) => return Event::Unknown { id, at },
            EndState::Label(label) => match label.as_str() {
                "failed" | "error" => Phase::Failed,
                "interrupted" | "cancelled" | "canceled" => Phase::Interrupted,
                "completed" | "success" => Phase::Completed,
                _ => return Event::Unknown { id, at },
            },
        },
        "item_completed" | "item_started" => {
            let activity = match payload.item.as_ref().map_or("", |i| i.tag.as_str()) {
                _ if tag == "item_started" => None,
                "CommandExecution" => Some(Activity::Command),
                "FileChange" => Some(Activity::FileChange),
                "McpToolCall" | "DynamicToolCall" => Some(Activity::Tool),
                "WebSearch" => Some(Activity::Search),
                "ImageView" => Some(Activity::Image),
                "AgentMessage" => Some(Activity::Progress),
                "Reasoning" => None,
                _ => return Event::Ignored,
            };
            return Event::Activity { id, activity, at };
        }
        _ if lifecycle => return Event::Unknown { id, at },
        _ => return Event::Ignored,
    };
    let Some(at) = at else {
        return Event::Malformed;
    };
    Event::Status(Turn {
        id,
        phase,
        at,
        last_event: at,
        activity: None,
        duration_ms: payload.duration_ms,
    })
}

#[derive(Default)]
pub struct Timeline {
    // At most one historical result from before installation, then observed turns.
    pub turns: Vec<Turn>,
    pub reached_history: bool,
    pub records: Records,
}

impl Timeline {
    pub fn accept(&mut self, line: &[u8], baseline: u64) {
        let next = match decode(line) {
            Event::Ignored => return,
            Event::Malformed => {
                self.records.malformed += 1;
                return;
            }
            Event::Activity { id, activity, at } => {
                if let Some(turn) = self.turns.last_mut()
                    && turn.phase == Phase::Running
                    && turn.id == id
                    && at.is_none_or(|a| a >= turn.last_event)
                {
                    turn.activity = activity;
                    if let Some(at) = at {
                        turn.last_event = at;
                    }
                }
                return;
            }
            Event::Unknown { id, at } => {
                self.records.unknown += 1;
                // Unknown lifecycle data never finishes a turn. An earlier
                // or unrelated record must not change the active task.
                if let Some(turn) = self.turns.last_mut()
                    && turn.id == id
                    && turn.phase.unresolved()
                    && at.is_none_or(|a| a >= turn.at)
                {
                    turn.phase = Phase::Unknown;
                    turn.activity = None;
                    return;
                }
                // A terminal record can be the very first event in a
                // truncated log. Keep it pending when it has its own time.
                let Some(at) = at else { return };
                Turn {
                    id,
                    phase: Phase::Unknown,
                    at,
                    last_event: at,
                    activity: None,
                    duration_ms: None,
                }
            }
            Event::Status(turn) => turn,
        };
        if let Some(last) = self.turns.last() {
            if next.at < last.at {
                return;
            }
            if last.id == next.id {
                // A duplicate start or terminal must never un-complete or re-notify.
                if !last.phase.unresolved() || next.phase.unresolved() {
                    return;
                }
                self.turns.pop();
            } else if self.turns.iter().any(|t| t.id == next.id) {
                return;
            } else if last.phase.unresolved() {
                // Different turn. Don't label the lost turn successful.
                if next.phase != Phase::Running {
                    return;
                }
                self.turns.pop();
            }
        }
        if next.at < baseline {
            self.reached_history = true;
            self.turns.clear();
        }
        self.turns.push(next);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicates_foreign_updates_and_out_of_order_events() {
        let mut timeline = Timeline::default();
        for line in [
            r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"a","started_at":1}}"#,
            r#"{"type":"event_msg","payload":{"type":"task_complete","turn_id":"a","completed_at":4}}"#,
            r#"{"type":"event_msg","payload":{"type":"task_complete","turn_id":"a","completed_at":6}}"#,
            r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"a","started_at":9}}"#,
            r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"b","started_at":7}}"#,
            r#"{"type":"event_msg","payload":{"type":"turn_aborted","turn_id":"a","completed_at":8}}"#,
            r#"{"type":"event_msg","payload":{"type":"item_completed","turn_id":"b","item":{"type":"FileChange","changes":"untrusted text"}}}"#,
            r#"{"type":"event_msg","payload":{"type":"item_completed","turn_id":"a","item":{"type":"CommandExecution"}}}"#,
            r#"{"type":"event_msg","payload":{"type":"error","turn_id":"b","completed_at":10}}"#,
        ] {
            timeline.accept(line.as_bytes(), 0);
        }
        assert_eq!(timeline.turns.len(), 2);
        assert_eq!(timeline.turns[0].at, 4000);
        assert_eq!(timeline.turns[1].phase, Phase::Running);
        assert_eq!(timeline.turns[1].activity, Some(Activity::FileChange));
    }

    #[test]
    fn unrelated_messages_may_use_different_payload_fields() {
        let mut timeline = Timeline::default();
        for line in [
            r#"{"type":"event_msg","payload":{"type":"token_count","item":false,"status":24}}"#,
            r#"{"type":"event_msg","payload":{"type":"turn_diff","turn_id":"a","item":{"contents":[]}}}"#,
            r#"{"type":"context","payload":["unrelated"]}"#,
        ] {
            timeline.accept(line.as_bytes(), 0);
        }
        assert_eq!(timeline.records, Records::default());
        assert!(timeline.turns.is_empty());
    }

    #[test]
    fn handles_terminal_events_and_precise_dates() {
        for (ty, phase) in [
            ("turn_aborted", Phase::Interrupted),
            ("turn_failed", Phase::Failed),
            ("task_complete", Phase::Completed),
        ] {
            let mut timeline = Timeline::default();
            let line = format!(
                r#"{{"timestamp":"1970-01-01T00:00:02.500Z","type":"event_msg","payload":{{"type":"{ty}","turn_id":"a","last_agent_message":"private result"}}}}"#
            );
            timeline.accept(line.as_bytes(), 3000);
            assert!(timeline.reached_history);
            assert_eq!(timeline.turns[0].at, 2500);
            assert_eq!(timeline.turns[0].phase, phase);
            assert_eq!(timeline.turns[0].activity, None);
        }
    }

    #[test]
    fn preserves_recorded_duration_for_localized_summaries() {
        for elapsed in [0, 1, 5_234, 138_123, 7_504_123] {
            let mut timeline = Timeline::default();
            let line = format!(
                r#"{{"type":"event_msg","payload":{{"type":"task_complete","turn_id":"a","completed_at":8000,"duration_ms":{elapsed},"last_agent_message":"private"}}}}"#
            );
            timeline.accept(line.as_bytes(), 0);
            assert_eq!(timeline.turns[0].duration_ms, Some(elapsed));
        }
    }

    #[test]
    fn subagents_and_malformed_ids_are_not_tasks() {
        assert!(matches!(session(br#"{"type":"session_meta","payload":{"id":"abc","source":{"subagent":{"thread_spawn":{}}}}}"#), Session::Skip));
        assert!(matches!(
            session(br#"{"type":"session_meta","payload":{"id":"bad/1"}}"#),
            Session::Unknown
        ));
        assert!(name(br#"{"id":"bad/1","thread_name":"test"}"#).is_none());
    }
}
