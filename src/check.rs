//! Read-only diagnostic. Do not print paths, thread identifiers or titles.
use crate::model::{Board, Health, Phase, now_ms};
use crate::settings::Settings;
use crate::source::Source;
use std::path::PathBuf;

pub fn check(root: PathBuf, file: PathBuf) -> bool {
    let config = Settings::load(&file);
    let settings_ok = config.is_ok();
    let settings = config.unwrap_or_default();
    let mut source = Source::new(root);
    let Ok(scan) = source.scan(settings.baseline.unwrap_or_else(now_ms)) else {
        println!("source=offline");
        return false;
    };
    let board = Board::from_tasks(&scan.tasks, &settings);
    let (running, unread) = board.counts();
    let named = board
        .tasks
        .iter()
        .filter(|t| t.title != "未命名任务")
        .count();
    let current_running = std::env::var("CODEX_THREAD_ID").ok().map(|id| {
        board.tasks.iter().any(|t| {
            t.id.split_once('/').is_some_and(|(thread, _)| thread == id)
                && t.phase == Phase::Running
        })
    });
    println!(
        "source={:?} tasks={} named={} running={} unread={} visible={} settings_ok={} current_running={:?}",
        scan.health,
        board.tasks.len(),
        named,
        running,
        unread,
        board.shortlist.len(),
        settings_ok,
        current_running
    );
    scan.health == Health::Ready && settings_ok
}
