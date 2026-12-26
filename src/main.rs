#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod capture;
mod check;
#[cfg(windows)]
mod desktop;
mod diagnostics;
mod engine;
mod events;
mod language;
mod model;
mod notifications;
mod settings;
mod source;
mod system;

use std::{env, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    // Used by the per-user installer after it has registered the external
    // package. No first run, WebView or notification access in this process.
    #[cfg(windows)]
    if env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--check-identity")
    {
        return if desktop::has_identity() {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    let codex = env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("USERPROFILE").unwrap_or_default()).join(".codex")
        });
    let data = env::var_os("DISLAND_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Disland")
        });
    let check = env::args_os().nth(1).is_some_and(|arg| arg == "--check");
    if !codex.is_absolute() || !data.is_absolute() {
        #[cfg(windows)]
        if !check {
            desktop::show_error(
                language::Language::System.resolve(),
                desktop::Startup::Paths,
            );
        }
        eprintln!("Disland needs absolute Codex and app data directories.");
        return ExitCode::FAILURE;
    }
    if check {
        return if check::check(codex, data.join("state.json")) {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    #[cfg(windows)]
    if let Err(error) = desktop::run(codex, &data) {
        let settings = settings::Settings::load(&data.join("state.json")).unwrap_or_default();
        desktop::show_error(settings.language.resolve(), error);
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
