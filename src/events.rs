//! Decode the small subset of the local rollout format used by Disland.
//! Serde skips prompts, messages, tool parameters and results.
use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::model::Phase;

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
    status: Option<String>,
    item: Option<Item>,
}

#[derive(Deserialize)]
struct Item {
    #[serde(rename = "type")]
    tag: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    pub id: String,
    pub phase: Phase,
    pub at: u64,
    pub note: &'static str,
    pub duration_ms: Option<u64>,
}

impl Turn {
    pub fn summary(&self) -> String {
        let Some(elapsed) = self.duration_ms.filter(|_| self.phase != Phase::Running) else {
            return self.note.to_owned();
        };
        let seconds = elapsed / 1000;
        let time = match seconds {
            0 => "不到 1 秒".to_owned(),
            1..60 => format!("{seconds} 秒"),
            60..3600 => format!("{} 分 {} 秒", seconds / 60, seconds % 60),
            _ => format!("{} 小时 {} 分", seconds / 3600, seconds / 60 % 60),
        };
        match self.phase {
            Phase::Completed => format!("执行用时 {time}"),
            Phase::Interrupted => format!("已中断 · 用时 {time}"),
            Phase::Failed => format!("失败 · 用时 {time}"),
            Phase::Running => unreachable!(),
        }
    }
}

enum Event {
    Status(Turn),
    Activity { id: String, label: &'static str },
}

fn decode(line: &[u8]) -> Option<Event> {
    let msg = serde_json::from_slice::<Envelope<Payload>>(line).ok()?;
    if msg.tag != "event_msg" {
        return None;
    }
    let payload = msg.payload;
    let id = payload.turn_id.filter(|id| valid_id(id))?;
    let (phase, note) = match payload.tag.as_str() {
        "task_started" | "turn_started" => (Phase::Running, "正在处理任务"),
        "turn_aborted" | "task_aborted" | "turn_interrupted" => {
            (Phase::Interrupted, "本轮执行已中断")
        }
        "turn_failed" | "task_failed" => (Phase::Failed, "本轮执行失败"),
        "task_complete" | "turn_completed" | "task_completed" => match payload.status.as_deref() {
            Some("failed" | "error") => (Phase::Failed, "本轮执行失败"),
            Some("interrupted" | "cancelled" | "canceled") => {
                (Phase::Interrupted, "本轮执行已中断")
            }
            Some("completed" | "success") | None => (Phase::Completed, "本轮执行已完成"),
            _ => return None,
        },
        "item_completed" => {
            let label = match payload.item?.tag.as_str() {
                "CommandExecution" => "最近执行了命令",
                "FileChange" => "最近更新了文件",
                "McpToolCall" | "DynamicToolCall" => "最近调用了工具",
                "WebSearch" => "最近进行了搜索",
                "ImageView" => "最近查看了图片",
                "AgentMessage" => "已更新任务进展",
                "Reasoning" => "正在处理任务",
                _ => return None,
            };
            return Some(Event::Activity { id, label });
        }
        _ => return None,
    };
    let numeric = if phase == Phase::Running {
        payload.started_at
    } else {
        payload.completed_at
    };
    let at = msg
        .timestamp
        .as_ref()
        .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
        .and_then(|t| u64::try_from(t.unix_timestamp_nanos() / 1_000_000).ok())
        .or_else(|| numeric.map(|n| if n < 100_000_000_000 { n * 1000 } else { n }))?;
    Some(Event::Status(Turn {
        id,
        phase,
        at,
        note,
        duration_ms: payload.duration_ms,
    }))
}

#[derive(Default)]
pub struct Timeline {
    // At most one historical result from before installation, then observed turns.
    pub turns: Vec<Turn>,
    pub reached_history: bool,
}

impl Timeline {
    pub fn accept(&mut self, line: &[u8], baseline: u64) {
        let Some(event) = decode(line) else { return };
        let next = match event {
            Event::Activity { id, label } => {
                if let Some(turn) = self.turns.last_mut()
                    && turn.phase == Phase::Running
                    && turn.id == id
                {
                    turn.note = label;
                }
                return;
            }
            Event::Status(turn) => turn,
        };
        if let Some(last) = self.turns.last() {
            if next.at < last.at {
                return;
            }
            if last.id == next.id {
                // A duplicate start or terminal must never un-complete or re-notify.
                if last.phase != Phase::Running || next.phase == Phase::Running {
                    return;
                }
                self.turns.pop();
            } else if self.turns.iter().any(|t| t.id == next.id) {
                return;
            } else if last.phase == Phase::Running {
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
        assert_eq!(timeline.turns[1].note, "最近更新了文件");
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
            assert!(!timeline.turns[0].note.contains("private"));
        }
    }

    #[test]
    fn uses_recorded_duration_without_showing_messages() {
        for (elapsed, expected) in [
            (1, "不到 1 秒"),
            (5_234, "5 秒"),
            (138_123, "2 分 18 秒"),
            (7_504_123, "2 小时 5 分"),
        ] {
            let mut timeline = Timeline::default();
            let line = format!(
                r#"{{"type":"event_msg","payload":{{"type":"task_complete","turn_id":"a","completed_at":8000,"duration_ms":{elapsed},"last_agent_message":"private"}}}}"#
            );
            timeline.accept(line.as_bytes(), 0);
            assert_eq!(timeline.turns[0].summary(), format!("执行用时 {expected}"));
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
