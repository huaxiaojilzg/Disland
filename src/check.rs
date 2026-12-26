//! Read-only diagnostic. Do not print paths, thread identifiers or titles.
use crate::diagnostics::Issue;
use crate::model::{Board, Health, Kind, now_ms};
use crate::settings::Settings;
use crate::source::Source;
use std::path::PathBuf;

pub fn check(root: PathBuf, file: PathBuf) -> bool {
    let config = Settings::load(&file);
    let storage = config.as_ref().err().map(Issue::from);
    let settings_ok = config.is_ok();
    let settings = config.unwrap_or_default();
    let mut source = Source::new(root);
    let now = now_ms();
    let scan = match source.scan(settings.baseline.unwrap_or(now)) {
        Ok(scan) => scan,
        Err(error) => {
            println!(
                "source=offline settings_ok={settings_ok} directory={:?} storage={storage:?}",
                Issue::from(&error)
            );
            return false;
        }
    };
    let report = scan.report;
    let rows = report.records;
    let board = Board::from_tasks(&scan.tasks, &settings, now, &Default::default());
    let pending = board
        .tasks
        .iter()
        .filter(|t| t.kind == Kind::Pending)
        .count();
    let (running, unread) = board.counts();
    let named = board.tasks.iter().filter(|t| !t.title.is_empty()).count();
    let current_running = std::env::var("CODEX_THREAD_ID").ok().map(|id| {
        board.tasks.iter().any(|t| {
            t.id.split_once('/').is_some_and(|(thread, _)| thread == id) && t.kind == Kind::Running
        })
    });
    println!(
        "source={:?} tasks={} named={} running={} unread={} visible={} settings_ok={} current_running={:?} pending={pending} logs={} index={:?} unnamed={} unreadable={} unknown={} malformed={} oversized={} unfinished={} storage={storage:?}",
        scan.health,
        board.tasks.len(),
        named,
        running,
        unread,
        board.shortlist.len(),
        settings_ok,
        current_running,
        report.logs,
        report.index,
        report.unnamed,
        report.unreadable,
        rows.unknown,
        rows.malformed,
        rows.oversized,
        rows.unfinished,
    );
    scan.health == Health::Ready && settings_ok
}
