use super::*;
use crate::model::Kind;
use std::fs::{self, OpenOptions};
use std::io::Write;
use tempfile::{TempDir, tempdir};

const HEADER: &str =
    r#"{"type":"session_meta","payload":{"id":"work","source":"vscode","thread_source":"user"}}"#;
const START: &str =
    r#"{"type":"event_msg","payload":{"type":"task_started","turn_id":"a","started_at":1}}"#;
const DONE: &str = r#"{"type":"event_msg","payload":{"type":"task_complete","turn_id":"a","completed_at":5,"duration_ms":4100,"last_agent_message":"private"}}"#;

struct Fixture {
    _dir: TempDir,
    root: PathBuf,
    log: PathBuf,
    state: PathBuf,
    index: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempdir().unwrap();
        let root = dir.path().join("codex");
        let log = root.join("sessions/2026/01/02/rollout-work.jsonl");
        let state = dir.path().join("local/state.json");
        let index = root.join("session_index.jsonl");
        fs::create_dir_all(log.parent().unwrap()).unwrap();
        Self {
            _dir: dir,
            root,
            log,
            state,
            index,
        }
    }

    fn engine(&self) -> Engine {
        Engine::new(self.root.clone(), self.state.clone())
    }

    fn append(&self, text: &str) {
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
    }

    fn name(&self, title: &str) {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.index)
            .unwrap();
        writeln!(
            file,
            "{}",
            serde_json::json!({"id":"work","thread_name":title})
        )
        .unwrap();
    }

    fn baseline(&self) {
        Settings {
            baseline: Some(2000),
            ..Settings::default()
        }
        .save(&self.state)
        .unwrap();
    }
}

fn mark(id: &str, read: bool) -> Command {
    Command::Mark {
        id: id.to_owned(),
        read,
    }
}

#[test]
fn resuming_an_unread_chat_shows_only_the_new_running_turn() {
    let f = Fixture::new();
    f.baseline();
    f.name("重复运行");
    let mut engine = f.engine();
    f.append(&format!("{HEADER}\n{START}\n{DONE}\n"));
    assert_eq!(engine.apply(Command::Refresh).shortlist, ["work/a"]);
    let again = START.replace("\"a\"", "\"b\"").replace(":1}", ":6}");
    f.append(&format!("{again}\n"));
    let board = engine.apply(Command::Refresh);
    assert_eq!(board.shortlist, ["work/b"]);
    assert_eq!(board.counts(), (1, 0));
    assert_eq!(board.tasks.len(), 1);
    assert_eq!(board, f.engine().apply(Command::Refresh));
}

#[test]
fn viewing_and_manually_keeping_unread_are_distinct_across_turns_and_restarts() {
    let f = Fixture::new();
    f.baseline();
    f.append(&format!("{HEADER}\n{START}\n"));
    let mut engine = f.engine();
    let view = |id: &str| Command::Viewed { id: id.into() };
    let running = engine.apply(Command::Refresh);
    assert_eq!(engine.apply(view("work/a")), running);
    f.append(&format!("{DONE}\n"));
    assert_eq!(engine.apply(Command::Refresh).counts(), (0, 1));
    assert_eq!(engine.apply(view("work/a")).counts(), (0, 0));
    assert_eq!(engine.apply(view("work/a")).counts(), (0, 0));
    assert!(engine.apply(mark("work/a", false)).tasks[0].kept_unread);
    let mut engine = f.engine();
    engine.apply(Command::Refresh);
    assert_eq!(engine.apply(view("work/a")).counts(), (0, 1));

    f.append(&format!(
        "{}\n",
        START.replace("\"a\"", "\"b\"").replace(":1}", ":6}")
    ));
    let again = engine.apply(Command::Refresh);
    assert_eq!(again.counts(), (1, 1));
    assert!(
        again
            .tasks
            .iter()
            .any(|t| t.id == "work/a" && t.previous && t.kept_unread)
    );
    assert_eq!(again.shortlist, ["work/b"]);
    f.append(&format!(
        "{}\n",
        DONE.replace("\"a\"", "\"b\"").replace(":5,", ":8,")
    ));
    assert_eq!(engine.apply(Command::Refresh).counts(), (0, 2));
    assert_eq!(engine.apply(view("work/a")).counts(), (0, 2));
    let read_new = engine.apply(view("work/b"));
    assert_eq!(read_new.counts(), (0, 1));
    assert!(read_new.shortlist.is_empty());
    let cleared = engine.apply(mark("work/a", true));
    assert_eq!(cleared.counts(), (0, 0));
    assert_eq!(cleared.tasks.len(), 1);
    assert_eq!(cleared, f.engine().apply(Command::Refresh));
}

#[test]
fn neko_greets_only_observed_successes_and_respects_persisted_preferences() {
    let f = Fixture::new();
    f.baseline();
    f.append(&format!("{HEADER}\n{START}\n"));
    let mut engine = f.engine();
    let running = engine.apply(Command::Refresh);
    assert!(!running.hide_tether && !running.mute_greeting);
    f.append(&format!("{DONE}\n"));
    let finished = engine.apply(Command::Refresh);
    assert_eq!(finished.completions_since(&running), 1);
    assert_eq!(finished.completions_since(&Board::default()), 0);
    assert_eq!(finished.completions_since(&finished), 0);
    assert_eq!(
        engine
            .apply(mark("work/a", true))
            .completions_since(&finished),
        0
    );
    let mut stale = running.clone();
    stale.health = Health::Offline;
    assert_eq!(finished.completions_since(&stale), 0);
    for phase in [Phase::Failed, Phase::Interrupted] {
        let mut problem = finished.clone();
        problem.tasks[0].phase = phase;
        assert_eq!(problem.completions_since(&running), 0);
    }
    assert!(engine.apply(Command::ToggleTether).hide_tether);
    engine.apply(Command::ToggleGreeting);
    let restored = f.engine().apply(Command::Refresh);
    assert!(restored.hide_tether && restored.mute_greeting);
    assert_eq!(restored.completions_since(&running), 0);
    assert!(!engine.apply(Command::ToggleGreeting).mute_greeting);
}

#[test]
fn switching_languages_keeps_the_same_tasks_and_preferences_even_when_offline() {
    use crate::language::Locale;
    let f = Fixture::new();
    f.baseline();
    f.name("未命名任务");
    f.append(&format!("{HEADER}\n{START}\n{DONE}\n"));
    let mut engine = f.engine();
    engine.apply(Command::Refresh);
    engine.apply(Command::ToggleTether);
    engine.apply(Command::ToggleGreeting);
    engine.apply(mark("work/a", true));
    let first = engine.apply(mark("work/a", false));
    fs::rename(f.root.join("sessions"), f.root.join("parked")).unwrap();
    assert_eq!(engine.apply(Command::Refresh).health, Health::Offline);
    for (choice, locale, value) in [
        (Language::English, Locale::English, "en"),
        (Language::Chinese, Locale::Chinese, "zh-CN"),
        (Language::System, Language::System.resolve(), "system"),
    ] {
        let board = engine.apply(Command::SetLanguage(choice));
        assert_eq!((board.language, board.locale), (choice, locale));
        assert_eq!(board.tasks, first.tasks);
        assert_eq!(board.tasks[0].title, "未命名任务");
        assert!(board.tasks[0].kept_unread);
        assert_eq!(board.shortlist, first.shortlist);
        assert_eq!(serde_json::to_value(&board).unwrap()["language"], value);
        assert!(!board.save_failed);
        let restored = f.engine().apply(Command::Refresh);
        assert_eq!(restored.language, choice);
        assert!(restored.hide_tether && restored.mute_greeting);
    }
}

#[test]
fn first_run_baselines_history_and_never_writes_to_codex() {
    let f = Fixture::new();
    f.name("测试标题");
    let content = format!("{HEADER}\n{START}\n{DONE}\n");
    f.append(&content);
    let mut engine = f.engine();
    let board = engine.apply(Command::Refresh);
    assert_eq!(board.health, Health::Ready);
    assert_eq!(board.counts(), (0, 0));
    assert_eq!(board.tasks[0].title, "测试标题");
    assert_eq!(board.tasks[0].duration_ms, Some(4100));
    assert_eq!(board.tasks[0].kind, Kind::Read);
    assert!(!serde_json::to_string(&board).unwrap().contains("private"));
    assert_eq!(engine.apply(mark("work/a", false)).counts(), (0, 1));
    let board = f.engine().apply(Command::Refresh);
    assert_eq!(board.counts(), (0, 1));
    let stored = fs::read_to_string(&f.state).unwrap();
    assert!(!stored.contains("测试标题") && !stored.contains("private"));
    assert_eq!(fs::read_to_string(&f.log).unwrap(), content);
}

#[test]
fn partial_lines_renames_duplicates_and_new_turns_survive_restart() {
    let f = Fixture::new();
    f.baseline();
    let mut engine = f.engine();
    f.append(&format!("{HEADER}\n{START}"));
    assert!(engine.apply(Command::Refresh).tasks.is_empty());
    f.append("\n");
    let board = engine.apply(Command::Refresh);
    assert!(board.tasks[0].title.is_empty());
    assert_eq!(board.counts(), (1, 0));
    assert_eq!(engine.apply(mark("work/a", true)), board);
    assert_eq!(engine.apply(mark("unknown/id", true)), board);
    f.name("旧标题");
    f.name("新标题\n  <b>文本</b>");
    f.append(&DONE[..22]);
    let board = engine.apply(Command::Refresh);
    assert_eq!(board.tasks[0].title, "新标题 <b>文本</b>");
    assert_eq!(board.counts(), (1, 0));
    f.append(&format!("{}\r\n{DONE}\n", &DONE[22..]));
    let board = engine.apply(Command::Refresh);
    assert_eq!(board.counts(), (0, 1));
    assert_eq!(board.tasks.len(), 1);
    assert_eq!(engine.apply(mark("work/a", true)).counts(), (0, 0));
    f.append(&format!(
        "{}\n{}\n",
        START.replace("\"a\"", "\"b\"").replace(":1}", ":6}"),
        DONE.replace("\"a\"", "\"b\"").replace(":5,", ":10,")
    ));
    let board = engine.apply(Command::Refresh);
    assert_eq!(board.counts(), (0, 1));
    assert_eq!(board.shortlist, ["work/b"]);
    assert_eq!(board, f.engine().apply(Command::Refresh));
}

#[test]
fn unavailable_sources_do_not_reset_read_state_or_invent_success() {
    let f = Fixture::new();
    let mut engine = f.engine();
    let sessions = f.root.join("sessions");
    let parked = f.root.join("parked");
    fs::rename(&sessions, &parked).unwrap();
    let board = engine.apply(Command::Refresh);
    assert_eq!(board.health, Health::Offline);
    assert!(board.last_sync.is_none());
    assert!(!f.state.exists());
    fs::rename(&parked, &sessions).unwrap();
    f.append(&format!("{HEADER}\n{START}\n"));
    let first = engine.apply(Command::Refresh);
    assert_eq!(first.counts(), (1, 0));
    fs::rename(&sessions, &parked).unwrap();
    let offline = engine.apply(Command::Refresh);
    assert_eq!(offline.health, Health::Offline);
    assert_eq!(offline.tasks, first.tasks);
    assert!(offline.last_sync.is_some());
    fs::rename(&parked, &sessions).unwrap();
    fs::write(&f.log, "invalid header\n").unwrap();
    let partial = engine.apply(Command::Refresh);
    assert_eq!(partial.health, Health::Partial);
    assert_eq!(partial.tasks, first.tasks);
    fs::write(&f.log, format!("{HEADER}\n{DONE}\n")).unwrap();
    let restored = engine.apply(Command::Refresh);
    assert_eq!(restored.health, Health::Ready);
    assert_eq!(restored.tasks[0].phase, Phase::Completed);
    fs::rename(&f.log, f.root.join("archived.jsonl")).unwrap();
    assert!(engine.apply(Command::Refresh).tasks.is_empty());
}

#[test]
fn subagents_archives_and_other_jsonl_files_are_not_displayed() {
    let f = Fixture::new();
    let sub = r#"{"type":"session_meta","payload":{"id":"bot","source":{"subagent":{"thread_spawn":{}}}}}"#;
    f.append(&format!("{sub}\n{START}\n"));
    for path in [
        "archived_sessions/rollout-archived.jsonl",
        "sessions/2026/01/02/ignore.jsonl",
        "sessions/backups/rollout-skip.jsonl",
    ] {
        let target = f.root.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, format!("{HEADER}\n{START}\n")).unwrap();
    }
    let board = f.engine().apply(Command::Refresh);
    assert_eq!(board.health, Health::Ready);
    assert!(board.tasks.is_empty());
}

#[test]
fn damaged_settings_are_preserved_and_failed_writes_retry() {
    let f = Fixture::new();
    fs::create_dir_all(f.state.parent().unwrap()).unwrap();
    fs::write(&f.state, "broken").unwrap();
    let mut engine = f.engine();
    assert!(engine.apply(Command::Refresh).save_failed);
    assert!(engine.apply(Command::ToggleGreeting).save_failed);
    let board = engine.apply(Command::SetLanguage(Language::English));
    assert!(board.save_failed);
    assert_eq!(board.language, Language::English);
    assert_eq!(fs::read_to_string(&f.state).unwrap(), "broken");

    fs::remove_file(&f.state).unwrap();
    let conflict = f.state.with_extension("json.tmp");
    fs::create_dir(&conflict).unwrap();
    let mut engine = f.engine();
    assert!(engine.apply(Command::Refresh).save_failed);
    fs::remove_dir(&conflict).unwrap();
    assert!(!engine.apply(Command::Refresh).save_failed);
    assert!(Settings::load(&f.state).unwrap().baseline.is_some());
}

#[test]
fn worker_publishes_status_changes_and_stops_cleanly() {
    let f = Fixture::new();
    f.baseline();
    f.append(&format!("{HEADER}\n{START}\n"));
    let (tx, rx) = mpsc::channel();
    let worker = Worker::start(f.root.clone(), f.state.clone(), move |b| {
        tx.send(b).unwrap()
    });
    let wait = Duration::from_secs(5);
    assert_eq!(rx.recv_timeout(wait).unwrap().counts(), (1, 0));
    worker.sender.send(Command::Refresh).unwrap();
    worker.sender.send(Command::ToggleTether).unwrap();
    assert!(rx.recv_timeout(wait).unwrap().hide_tether);
    f.append(&format!("{DONE}\n"));
    worker.sender.send(Command::Refresh).unwrap();
    let board = rx.recv_timeout(wait).unwrap();
    assert_eq!(board.counts(), (0, 1));
    drop(worker);
    assert_eq!(rx.recv_timeout(wait), Err(RecvTimeoutError::Disconnected));
}
