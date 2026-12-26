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

#[test]
fn capture_preferences_persist_without_exposing_them_in_task_payloads() {
    use crate::capture::{Preferences, Shortcut};
    let fixture = Fixture::new();
    let mut engine = fixture.engine();
    let prefs = Preferences {
        delay: 5,
        shortcut: Some(Shortcut {
            ctrl: true,
            alt: false,
            shift: true,
            key: b'K',
        }),
        show_button: false,
        exclude_history: true,
    };
    let board = engine.apply(Command::Capture(prefs));
    assert_eq!(board.capture, prefs);
    assert!(
        serde_json::to_value(&board)
            .unwrap()
            .get("capture")
            .is_none()
    );
    assert_eq!(fixture.engine().settings.capture, prefs);
    engine.apply(Command::Capture(Preferences { delay: 9, ..prefs }));
    assert_eq!(engine.settings.capture, prefs);
    let persisted: serde_json::Value =
        serde_json::from_slice(&fs::read(&fixture.state).unwrap()).unwrap();
    assert_eq!(
        persisted["capture"],
        serde_json::json!({
            "shortcut":{"ctrl":true,"alt":false,"shift":true,"key":75},
            "delay":5,"excludeHistory":true,"showButton":false
        })
    );
    engine.apply(Command::Capture(Preferences::default()));
    assert_eq!(fixture.engine().settings.capture, Preferences::default());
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
        let mut engine = Engine::new(self.root.clone(), self.state.clone());
        engine.clock = || 15_000;
        engine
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
    let view = |id: &str| Command::Viewed {
        id: id.into(),
        at: if id == "work/b" { 8000 } else { 5000 },
    };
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
        assert!(board.storage.is_none());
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
    assert!(engine.apply(Command::Refresh).storage.is_some());
    assert!(engine.apply(Command::ToggleGreeting).storage.is_some());
    let board = engine.apply(Command::SetLanguage(Language::English));
    assert!(board.storage.is_some());
    assert_eq!(board.language, Language::English);
    assert_eq!(fs::read_to_string(&f.state).unwrap(), "broken");

    fs::remove_file(&f.state).unwrap();
    f.append(&format!("{HEADER}\n{START}\n"));
    let conflict = f.state.with_extension("json.tmp");
    fs::create_dir(&conflict).unwrap();
    let mut engine = f.engine();
    assert!(engine.apply(Command::Refresh).storage.is_some());
    fs::remove_dir(&conflict).unwrap();
    assert!(engine.apply(Command::Refresh).storage.is_none());
    assert!(Settings::load(&f.state).unwrap().baseline.is_some());
}

#[test]
fn worker_publishes_status_changes_and_stops_cleanly() {
    let f = Fixture::new();
    f.baseline();
    let start = START.replace(":1}", &format!(":{}}}", now_ms() - 1000));
    f.append(&format!("{HEADER}\n{start}\n"));
    let (tx, rx) = mpsc::channel();
    let worker = Worker::start(f.root.clone(), f.state.clone(), move |b| {
        tx.send(b).unwrap()
    });
    let wait = Duration::from_secs(5);
    assert_eq!(rx.recv_timeout(wait).unwrap().counts(), (1, 0));
    worker.sender.send(Command::Refresh).unwrap();
    worker.sender.send(Command::ToggleTether).unwrap();
    assert!(rx.recv_timeout(wait).unwrap().hide_tether);
    let done = DONE.replace(":5,", &format!(":{},", now_ms()));
    f.append(&format!("{done}\n"));
    worker.sender.send(Command::Refresh).unwrap();
    let board = rx.recv_timeout(wait).unwrap();
    assert_eq!(board.counts(), (0, 1));
    drop(worker);
    assert_eq!(rx.recv_timeout(wait), Err(RecvTimeoutError::Disconnected));
}

#[test]
fn long_turn_times_out_snoozes_and_resumes_only_with_matching_fresh_activity() {
    use crate::model::STALE_MS;
    let f = Fixture::new();
    f.baseline();
    f.append(&format!("{HEADER}\n{START}\n"));
    let mut engine = f.engine();
    engine.clock = || 999 + STALE_MS;
    let running = engine.apply(Command::Refresh);
    assert_eq!(running.counts(), (1, 0));
    engine.clock = || 1000 + STALE_MS;
    let stale = engine.apply(Command::Refresh);
    assert_eq!(stale.counts(), (0, 0));
    assert_eq!(stale.tasks[0].kind, Kind::Pending);
    assert_eq!(stale.tasks[0].phase, Phase::Running);
    assert_eq!(stale.tasks[0].last_event, 1000);
    assert_eq!(stale.shortlist, ["work/a"]);
    let snooze = |hidden| Command::Snooze {
        id: "work/a".into(),
        hidden,
    };
    assert!(engine.apply(snooze(true)).shortlist.is_empty());
    assert_eq!(engine.apply(snooze(false)), stale);
    engine.apply(snooze(true));
    let progress = r#"{"type":"event_msg","timestamp":"1970-01-01T00:30:00Z","payload":{"type":"item_completed","turn_id":"a","item":{"type":"FileChange"}}}"#;
    f.append(&format!("{}\n", progress.replace("\"a\"", "\"other\"")));
    assert!(engine.apply(Command::Refresh).shortlist.is_empty());
    f.append(&format!("{progress}\n"));
    let active = engine.apply(Command::Refresh);
    assert_eq!(active.counts(), (1, 0));
    assert_eq!(active.tasks[0].at, 1000);
    assert_eq!(active.tasks[0].last_event, 1_800_000);
    assert!(!active.tasks[0].snoozed);
    engine.clock = || STALE_MS * 2;
    let pending = engine.apply(Command::Refresh);
    assert_eq!(pending.shortlist, ["work/a"]);
    f.append(&format!("{}\n", DONE.replace(":5,", ":3200,")));
    let late = engine.apply(Command::Refresh);
    assert_eq!(late.counts(), (0, 1));
    assert_eq!(late.completions_since(&pending), 0);
}

#[test]
fn unknown_lifecycle_is_partial_and_late_results_and_new_turns_recover() {
    for future in [
        DONE.replace("task_complete", "task_finished_v2"),
        DONE.replace(
            r#""completed_at""#,
            r#""status":{"code":204},"completed_at""#,
        ),
        DONE.replace(r#""completed_at""#, r#""status":null,"completed_at""#),
        DONE.replace(
            "\"completed_at\"",
            "\"status\":\"future_state\",\"completed_at\"",
        ),
    ] {
        let f = Fixture::new();
        f.baseline();
        f.append(&format!("{HEADER}\n{START}\n{future}\n"));
        let mut engine = f.engine();
        let gap = engine.apply(Command::Refresh);
        assert_eq!(gap.health, Health::Partial);
        assert_eq!(gap.report.records.unknown, 1);
        assert_eq!(gap.tasks[0].kind, Kind::Pending);
        assert_eq!(gap.tasks[0].phase, Phase::Unknown);
        assert_eq!(gap, engine.apply(Command::Refresh));
        assert_eq!(gap, engine.apply(mark("work/a", true)));
        f.append(&format!("{DONE}\n{DONE}\n"));
        let late = engine.apply(Command::Refresh);
        assert_eq!(late.counts(), (0, 1));
        assert_eq!(late.completions_since(&gap), 0);
        let again = START.replace("\"a\"", "\"b\"").replace(":1}", ":7}");
        fs::write(&f.log, format!("{HEADER}\n{START}\n{future}\n{again}\n")).unwrap();
        let new_task = engine.apply(Command::Refresh);
        assert_eq!(new_task.counts(), (1, 0));
        assert_eq!(new_task.shortlist, ["work/b"]);
    }
}

#[test]
fn partial_log_can_verify_only_a_unique_complete_index_title() {
    let f = Fixture::new();
    f.append(&format!("{HEADER}\n{START}\nbad event\n"));
    f.name("renamed");
    f.name("renamed");
    let mut engine = f.engine();
    let board = engine.apply(Command::Refresh);
    assert_eq!(board.health, Health::Partial);
    assert!(board.tasks[0].unique_index_title);
    assert!(
        !serde_json::to_string(&board)
            .unwrap()
            .contains("uniqueIndexTitle")
    );

    // A duplicate may be absent from the task list precisely because a log
    // failed to parse. Never decide uniqueness from that list alone.
    let mut index = OpenOptions::new().append(true).open(&f.index).unwrap();
    writeln!(index, r#"{{"id":"other","thread_name":"renamed"}}"#).unwrap();
    assert!(!engine.apply(Command::Refresh).tasks[0].unique_index_title);
    f.name("new name");
    assert!(engine.apply(Command::Refresh).tasks[0].unique_index_title);
    write!(index, "unfinished").unwrap();
    assert!(!engine.apply(Command::Refresh).tasks[0].unique_index_title);
    writeln!(index).unwrap();
    assert!(!engine.apply(Command::Refresh).tasks[0].unique_index_title);
}

#[test]
fn partial_empty_unfinished_and_missing_index_are_distinct() {
    let f = Fixture::new();
    let mut engine = f.engine();
    let empty = engine.apply(Command::Refresh);
    assert_eq!(empty.health, Health::Ready);
    assert_eq!(empty.report.logs, 0);
    assert_eq!(empty.report.index, Some(Issue::Missing));
    f.append(&format!("{HEADER}\nnot json\n"));
    let broken = engine.apply(Command::Refresh);
    assert_eq!(broken.health, Health::Partial);
    assert_eq!(broken.report.records.malformed, 1);
    assert!(broken.tasks.is_empty());
    assert_eq!(broken, engine.apply(Command::Refresh));
    fs::write(&f.log, format!("{HEADER}\n{START}")).unwrap();
    let writing = engine.apply(Command::Refresh);
    assert_eq!(writing.report.records.unfinished, 1);
    assert_eq!(writing.health, Health::Ready);
    assert_eq!(writing.report.records.malformed, 0);
    let ignored = r#"{"type":"response_item","payload":{"type":"message","content":["secret"]}}"#;
    f.append(&format!("\n{ignored}\n"));
    let ready = engine.apply(Command::Refresh);
    assert_eq!(ready.report.records, Default::default());
    assert_eq!(ready.report.unnamed, 1);
    assert_eq!(ready.counts(), (1, 0));
    f.name("example");
    assert_eq!(engine.apply(Command::Refresh).report.unnamed, 0);
    f.append(&"x".repeat(2 * 1024 * 1024 + 8));
    let pending = engine.apply(Command::Refresh);
    assert_eq!(pending.report.records.unfinished, 1);
    assert_eq!(pending.report.records.oversized, 0);
    f.append(&format!("\n{DONE}\n"));
    let huge = engine.apply(Command::Refresh);
    assert_eq!(huge.health, Health::Ready);
    assert_eq!(huge.report.records.oversized, 1);
    assert_eq!(huge.report.records.unfinished, 0);
    assert_eq!(huge.tasks.len(), 1);
    assert_eq!(huge, engine.apply(Command::Retry));
    f.append("not json\n");
    let mixed = engine.apply(Command::Refresh);
    assert_eq!(mixed.health, Health::Partial);
    assert_eq!(mixed.report.records.oversized, 1);
    assert_eq!(mixed.report.records.malformed, 1);
    fs::write(&f.log, format!("{HEADER}\n{DONE}\n")).unwrap();
    assert_eq!(engine.apply(Command::Refresh).health, Health::Ready);
}

#[test]
fn privacy_is_armed_on_first_run_upgrade_failure_crash_and_restart() {
    for legacy in [false, true] {
        let f = Fixture::new();
        if legacy {
            f.baseline();
        }
        f.name("sensitive-title");
        f.append(&format!("{HEADER}\n{START}\n"));
        let mut engine = f.engine();
        let initial = engine.apply(Command::Refresh);
        let visible = |b: &Board| {
            b.page_json(false, false)
                .unwrap()
                .contains("sensitive-title")
        };
        assert_eq!(initial.show_titles, None);
        assert!(!visible(&initial));
        let shown = engine.apply(Command::Titles(true));
        assert!(visible(&shown));
        assert!(
            !shown
                .page_json(true, true)
                .unwrap()
                .contains("sensitive-title")
        );
        assert_eq!(Settings::load(&f.state).unwrap().show_titles, Some(false));
        engine.finish();
        assert_eq!(Settings::load(&f.state).unwrap().show_titles, Some(true));
        let mut engine = f.engine();
        assert!(visible(&engine.apply(Command::Refresh)));
        let conflict = f.state.with_extension("json.tmp");
        fs::create_dir(&conflict).unwrap();
        let hidden = engine.apply(Command::Titles(false));
        assert!(hidden.storage.is_some());
        assert!(!visible(&hidden));
        assert!(!visible(&engine.apply(Command::Titles(true))));
        engine.finish();
        fs::remove_dir(&conflict).unwrap();
        assert!(!visible(&f.engine().apply(Command::Refresh)));
    }
}

#[test]
fn reveal_requires_a_confirmed_choice_and_healthy_storage() {
    let f = Fixture::new();
    f.name("only-after-confirmation");
    f.append(&format!("{HEADER}\n{START}\n"));
    let mut engine = f.engine();
    let page = |board: &Board, hide: bool| {
        serde_json::from_str::<serde_json::Value>(&board.page_json(hide, true).unwrap()).unwrap()
    };
    let first = engine.apply(Command::Refresh);
    assert_eq!(page(&first, false)["tasks"][0]["title"], "");
    for previous in [first, engine.apply(Command::Titles(true))] {
        let revoking = page(&previous, true);
        assert_eq!(revoking["titleChangePending"], true);
        assert_eq!(revoking["tasks"][0]["title"], "");
    }
    let mut saved = engine.apply(Command::Titles(false));
    assert_eq!(page(&saved, true)["titleChangePending"], false);
    assert_eq!(
        page(&saved, false)["tasks"][0]["title"],
        "only-after-confirmation"
    );
    saved.storage = Some(Issue::Full);
    assert_eq!(page(&saved, false)["tasks"][0]["title"], "");
}

#[test]
fn demo_never_writes_a_baseline_or_changes_real_data_and_yields_to_real_updates() {
    let f = Fixture::new();
    let mut engine = f.engine();
    engine.apply(Command::Demo(true));
    let demo = engine.apply(Command::Refresh);
    assert!(demo.demo && !f.state.exists());
    f.append(&format!("{HEADER}\n{START}\n"));
    let actual = engine.apply(Command::Refresh);
    assert!(!actual.demo);
    assert_eq!(actual.counts(), (1, 0));
    f.append(&format!("{}\n", DONE.replace(":5,", ":20,")));
    assert_eq!(engine.apply(Command::Refresh).counts(), (0, 1));
    let stored = fs::read(&f.state).unwrap();
    let demo = engine.apply(Command::Demo(true));
    assert!(!demo.page_json(false, true).unwrap().contains("work/a"));
    engine.apply(mark("work/a", true));
    engine.apply(Command::Recover { restore: false });
    assert!(engine.apply(Command::Refresh).demo);
    assert_eq!(fs::read(&f.state).unwrap(), stored);
    assert_eq!(engine.apply(Command::Demo(false)).counts(), (0, 1));
}

#[test]
fn simultaneous_failures_can_be_retried_or_reset_without_destroying_originals() {
    let f = Fixture::new();
    let sessions = f.root.join("sessions");
    fs::rename(&sessions, f.root.join("parked")).unwrap();
    fs::create_dir_all(f.state.parent().unwrap()).unwrap();
    let original = br#"{"schema_version":99,"show_titles":true,"future":"sentinel"}"#;
    fs::write(&f.state, original).unwrap();
    let mut engine = f.engine();
    let board = engine.apply(Command::Refresh);
    assert_eq!(board.report.directory, Some(Issue::Missing));
    assert_eq!(board.storage, Some(Issue::Unsupported));
    assert_eq!(engine.apply(Command::Titles(true)).show_titles, Some(false));
    assert_eq!(fs::read(&f.state).unwrap(), original);
    let reset = engine.apply(Command::Recover { restore: false });
    assert_eq!(reset.recovery, Some(Recovery::Reset));
    assert!(reset.backup && reset.storage.is_none());
    let backup = f.state.with_file_name("backups").join("state-1.json");
    assert_eq!(fs::read(&backup).unwrap(), original);
    assert_eq!(reset.health, Health::Offline);
    let failed = engine.apply(Command::Recover { restore: true });
    assert_eq!(failed.recovery, Some(Recovery::Failed(Issue::Unsupported)));
    assert_eq!(fs::read(&backup).unwrap(), original);
    fs::write(&f.state, b"{").unwrap();
    let mut engine = f.engine();
    assert_eq!(engine.apply(Command::Refresh).storage, Some(Issue::Damaged));
    f.baseline();
    fs::rename(f.root.join("parked"), &sessions).unwrap();
    let retried = engine.apply(Command::Retry);
    assert_eq!(retried.storage, None);
    assert_eq!(retried.health, Health::Ready);
    assert_eq!(Settings::load(&f.state).unwrap().baseline, Some(2000));
}

#[test]
fn confirmed_jump_rechecks_current_turn_timestamp_kept_status_and_execution_result() {
    let f = Fixture::new();
    f.baseline();
    f.append(&format!("{HEADER}\n{START}\n{DONE}\n"));
    let mut engine = f.engine();
    let confirm = |at, phase| Command::Confirmed {
        id: "work/a".into(),
        at,
        phase,
        recovery_seq: 0,
    };
    let unread = engine.apply(Command::Refresh);
    assert_eq!(engine.apply(confirm(1000, Phase::Completed)), unread);
    assert_eq!(engine.apply(confirm(5000, Phase::Failed)), unread);
    assert_eq!(
        engine.apply(confirm(5000, Phase::Completed)).counts(),
        (0, 0)
    );
    let kept = engine.apply(mark("work/a", false));
    assert_eq!(engine.apply(confirm(5000, Phase::Completed)), kept);
    let again = START.replace("\"a\"", "\"b\"").replace(":1}", ":6}");
    f.append(&format!("{again}\n"));
    let active = engine.apply(Command::Refresh);
    assert_eq!(engine.apply(confirm(5000, Phase::Completed)), active);
    assert_eq!(active.counts(), (1, 1));
}

#[test]
fn recovery_invalidates_in_flight_jumps_even_for_an_identical_restored_task() {
    let f = Fixture::new();
    f.baseline();
    f.append(&format!("{HEADER}\n{START}\n{DONE}\n"));
    let mut engine = f.engine();
    let unread = engine.apply(Command::Refresh);
    let confirm = |recovery_seq| Command::Confirmed {
        id: "work/a".into(),
        at: 5000,
        phase: Phase::Completed,
        recovery_seq,
    };
    assert_eq!(unread.counts(), (0, 1));
    let reset = engine.apply(Command::Recover { restore: false });
    assert_eq!(reset.counts(), (0, 0));
    let restored = engine.apply(Command::Recover { restore: true });
    assert_eq!(restored.counts(), (0, 1));
    assert_ne!(reset.recovery_seq, restored.recovery_seq);
    assert_eq!(engine.apply(confirm(unread.recovery_seq)).counts(), (0, 1));
    assert_eq!(
        engine.apply(confirm(restored.recovery_seq)).counts(),
        (0, 0)
    );
}

#[test]
fn empty_connection_and_demo_wait_for_real_work_without_losing_the_first_unread() {
    let f = Fixture::new();
    let mut engine = f.engine();
    assert!(engine.apply(Command::Refresh).tasks.is_empty());
    assert!(!f.state.exists());
    engine.apply(Command::Demo(true));
    engine.clock = || 22_000;
    engine.apply(Command::Refresh);
    assert!(!f.state.exists());
    let done = DONE.replace(":5,", ":18,");
    f.append(&format!("{HEADER}\n{done}\n"));
    let live = engine.apply(Command::Refresh);
    assert!(!live.demo);
    assert_eq!(live.counts(), (0, 1));
    assert_eq!(live.completions_since(&Board::default()), 0);
    assert_eq!(Settings::load(&f.state).unwrap().baseline, Some(15000));
}

#[test]
fn never_overwrites_a_file_that_became_invalid_during_the_session() {
    let f = Fixture::new();
    f.baseline();
    let mut engine = f.engine();
    let visible = engine.apply(Command::Titles(true));
    assert_eq!(visible.show_titles, Some(true));
    fs::write(&f.state, "damaged").unwrap();
    let hidden = engine.apply(Command::ToggleTether);
    assert_eq!(hidden.show_titles, Some(false));
    assert_eq!(hidden.storage, Some(Issue::Damaged));
    engine.apply(Command::Refresh);
    engine.finish();
    assert_eq!(fs::read(&f.state).unwrap(), b"damaged");
}

#[test]
fn orphaned_unknown_end_is_a_pending_result_and_never_an_unread_success() {
    let f = Fixture::new();
    f.baseline();
    let end = DONE.replace("task_complete", "turn_ended_v2");
    f.append(&format!("{HEADER}\n{end}\n"));
    let mut engine = f.engine();
    let gap = engine.apply(Command::Refresh);
    assert_eq!(gap.tasks[0].kind, Kind::Pending);
    assert_eq!(gap.counts(), (0, 0));
    f.append(&format!("{DONE}\n"));
    let late = engine.apply(Command::Refresh);
    assert_eq!(late.tasks[0].kind, Kind::Unread);
    assert_eq!(late.completions_since(&gap), 0);
}

#[test]
fn snooze_expires_after_an_update_even_when_the_machine_slept_past_the_timeout() {
    let f = Fixture::new();
    f.baseline();
    f.append(&format!("{HEADER}\n{START}\n"));
    let mut engine = f.engine();
    engine.clock = || 3_700_000;
    engine.apply(Command::Refresh);
    assert!(
        engine
            .apply(Command::Snooze {
                id: "work/a".into(),
                hidden: true
            })
            .shortlist
            .is_empty()
    );
    let progress = r#"{"type":"event_msg","timestamp":"1970-01-01T00:05:00Z","payload":{"type":"item_completed","turn_id":"a","item":{"type":"FileChange"}}}"#;
    f.append(&format!("{progress}\n"));
    let later = engine.apply(Command::Refresh);
    assert_eq!(later.tasks[0].kind, Kind::Pending);
    assert_eq!(later.shortlist, ["work/a"]);
}

#[cfg(windows)]
#[test]
fn failed_startup_replacement_cannot_resurrect_a_title_grant_after_restart() {
    let f = Fixture::new();
    Settings {
        show_titles: Some(true),
        baseline: Some(2000),
        ..Default::default()
    }
    .save(&f.state)
    .unwrap();
    f.append(&format!("{HEADER}\n{START}\n"));
    let original = fs::metadata(&f.state).unwrap().permissions();
    let mut attributes = original.clone();
    attributes.set_readonly(true);
    fs::set_permissions(&f.state, attributes).unwrap();
    let mut blocked = f.engine();
    let initial = blocked.apply(Command::Refresh);
    assert_eq!(initial.storage, Some(Issue::Denied));
    assert_eq!(initial.show_titles, Some(false));
    blocked.apply(Command::Titles(false));
    blocked.finish();
    fs::set_permissions(&f.state, original).unwrap();
    let restarted = f.engine().apply(Command::Refresh);
    assert_eq!(restarted.storage, None);
    assert_eq!(restarted.show_titles, Some(false));
    assert_eq!(Settings::load(&f.state).unwrap().show_titles, Some(false));
}

#[test]
fn task_recovery_keeps_live_language_and_never_enables_notification_access_from_backup() {
    let f = Fixture::new();
    f.baseline();
    f.append(&format!("{HEADER}\n{DONE}\n"));
    let mut engine = f.engine();
    engine.apply(Command::Refresh);
    engine.apply(Command::SetLanguage(Language::Chinese));
    let prefs = crate::notifications::Preferences {
        enabled: true,
        preview: true,
        ..Default::default()
    };
    engine.apply(Command::Notifications(prefs));
    let capture = crate::capture::Preferences {
        shortcut: Some(crate::capture::Shortcut {
            ctrl: true,
            alt: false,
            shift: true,
            key: b'K',
        }),
        delay: 3,
        exclude_history: false,
        show_button: true,
    };
    engine.apply(Command::Capture(capture));
    engine.apply(mark("work/a", true));
    assert_eq!(
        engine.apply(Command::Recover { restore: false }).capture,
        capture
    );
    engine.apply(Command::Capture(Default::default()));
    engine.apply(Command::SetLanguage(Language::English));
    let quiet = crate::notifications::Preferences::default();
    engine.apply(Command::Notifications(quiet.clone()));
    let restored = engine.apply(Command::Recover { restore: true });
    assert_eq!(restored.capture, crate::capture::Preferences::default());
    assert_eq!(restored.language, Language::English);
    assert_eq!(restored.notifications, quiet);
    assert_eq!(restored.show_titles, Some(false));
    assert_eq!(restored.counts(), (0, 0));
    let restarted = f.engine().apply(Command::Refresh);
    assert_eq!(restarted.capture, crate::capture::Preferences::default());
    assert_eq!(restarted.language, Language::English);
    assert_eq!(restarted.notifications, quiet);
}

#[test]
fn tray_preferences_in_a_sample_never_create_a_reading_baseline() {
    let f = Fixture::new();
    let mut engine = f.engine();
    engine.apply(Command::Refresh);
    engine.apply(Command::Demo(true));
    let sample = engine.apply(Command::SetLanguage(Language::English));
    assert!(sample.demo);
    assert_eq!(sample.locale, crate::language::Locale::English);
    engine.apply(Command::ToggleGreeting);
    engine.apply(Command::ToggleTether);
    engine.apply(Command::Titles(false));
    let prefs = crate::system::Preferences {
        network: true,
        ..Default::default()
    };
    engine.apply(Command::System(prefs));
    let settings = Settings::load(&f.state).unwrap();
    assert_eq!(settings.system, prefs);
    assert_eq!(settings.language, Language::English);
    assert_eq!(settings.show_titles, Some(false));
    assert!(settings.hide_tether && settings.mute_greeting);
    assert!(settings.baseline.is_none() && settings.marks.is_empty());
}

#[test]
fn recovery_keeps_current_sensors_and_does_not_enable_older_selections() {
    let f = Fixture::new();
    f.baseline();
    let mut engine = f.engine();
    let initial = crate::system::Preferences {
        volume: true,
        microphone: true,
        follow_quiet: false,
        ..Default::default()
    };
    engine.apply(Command::System(initial));
    let reset = engine.apply(Command::Recover { restore: false });
    assert_eq!(reset.system, initial);
    assert_eq!(Settings::load(&f.state).unwrap().system, initial);
    let current = crate::system::Preferences {
        battery: true,
        ..Default::default()
    };
    engine.apply(Command::System(current));
    let restored = engine.apply(Command::Recover { restore: true });
    assert_eq!(restored.system, current);
    assert!(
        !restored
            .page_json(false, false)
            .unwrap()
            .contains("microphone")
    );
    assert_eq!(f.engine().apply(Command::Refresh).system, current);
}

#[test]
fn compatible_extensions_survive_preference_changes_reset_and_restore() {
    let f = Fixture::new();
    fs::create_dir_all(f.state.parent().unwrap()).unwrap();
    let extra = serde_json::json!({"visible":true, "otherOption":false, "quiet":true});
    let profile = serde_json::json!({
        "language":"en", "otherPreferences":extra, "theme":"cloud", "marks":{"earlier/turn":false}
    });
    fs::write(&f.state, profile.to_string()).unwrap();
    let mut engine = f.engine();
    let read =
        || serde_json::from_slice::<serde_json::Value>(&fs::read(&f.state).unwrap()).unwrap();
    let board = engine.apply(Command::Titles(false));
    assert_eq!(read()["otherPreferences"], extra);
    assert!(read().get("theme").is_none());
    assert!(
        !board
            .page_json(false, false)
            .unwrap()
            .contains("otherOption")
    );
    engine.apply(Command::Recover { restore: false });
    assert_eq!(read()["otherPreferences"], extra);
    assert!(read()["marks"].as_object().unwrap().is_empty());
    let mut current = read();
    current["otherPreferences"]["visible"] = false.into();
    fs::write(&f.state, current.to_string()).unwrap();
    engine.apply(Command::Recover { restore: true });
    assert_eq!(read()["otherPreferences"], current["otherPreferences"]);
    assert_eq!(read()["marks"]["earlier/turn"], false);
}
