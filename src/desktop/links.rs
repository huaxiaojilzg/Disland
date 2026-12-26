//! Only the native layer may turn a task from the latest snapshot into a URI.
//! No shell command, working directory, prompt or URL comes from the page.
use super::{client, wide};
use crate::model::Board;
use serde::Serialize;
use std::{
    mem::size_of,
    ptr::null,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread::{self, JoinHandle},
};
use windows_sys::{
    Win32::{
        System::Com::*,
        UI::{Shell::*, WindowsAndMessaging::SW_SHOWNORMAL},
    },
    core::w,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Outcome {
    Accepted,
    Invalid,
    Unavailable,
    Failed,
    Unconfirmed,
}

pub(super) struct Request {
    uri: String,
    pub title: String,
    pub match_rule: client::MatchRule,
}

impl Request {
    pub fn for_task(board: &Board, id: &str) -> Option<Self> {
        let task = board.tasks.iter().find(|task| task.id == id)?;
        let (thread, turn) = task.id.split_once('/')?;
        // The documented "new" route, paths, and query strings must never be
        // reachable, even from an untrusted or damaged local session index.
        if !crate::events::valid_id(turn)
            || thread.len() != 36
            || !thread.bytes().enumerate().all(|(i, c)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    c == b'-'
                } else {
                    c.is_ascii_hexdigit()
                }
            })
        {
            return None;
        }
        Some(Self {
            title: task.title.clone(),
            match_rule: client::match_rule(board, task, thread),
            uri: format!("codex://threads/{thread}"),
        })
    }
}

// Shell extensions and activation may block. Keep them off both the message
// pump and the session scanner, and join this thread before releasing the HWND.
pub(super) struct Opener {
    tx: Option<Sender<(Request, isize)>>,
    worker: Option<JoinHandle<()>>,
    stopping: Arc<AtomicBool>,
}

impl Opener {
    pub fn start(reply: impl Fn(Outcome) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel::<(Request, isize)>();
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = stopping.clone();
        let worker = thread::spawn(move || {
            let flags = (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32;
            let initialized = unsafe { CoInitializeEx(null(), flags) } >= 0;
            for (request, origin) in rx {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let result = if initialized {
                    // A launch can create a blank window before ShellExecute
                    // returns. Classify the start before handing off the URI.
                    let cold = !client::has_window();
                    // A queued click must not launch an app over a different
                    // foreground window the user has since switched to.
                    if origin == 0 || client::foreground() != origin {
                        Outcome::Unconfirmed
                    } else {
                        let outcome = dispatch(&request);
                        client::confirm(&request, origin, outcome, cold, &stop)
                    }
                } else {
                    Outcome::Failed
                };
                reply(result);
            }
            if initialized {
                unsafe { CoUninitialize() };
            }
        });
        Self {
            tx: Some(tx),
            worker: Some(worker),
            stopping,
        }
    }

    pub fn submit(&self, request: Request, origin: isize) -> bool {
        self.tx
            .as_ref()
            .is_some_and(|tx| tx.send((request, origin)).is_ok())
    }
}

impl Drop for Opener {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Relaxed);
        self.tx.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn dispatch(request: &Request) -> Outcome {
    let mut name = [0u16; 512];
    let mut size = name.len() as u32;
    // Check the Windows association first. If it is missing, leave the user
    // in Disland with the local detail and a retry action.
    let result = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_FRIENDLYAPPNAME,
            w!("codex"),
            null(),
            name.as_mut_ptr(),
            &mut size,
        )
    };
    if result < 0 || size <= 1 {
        return Outcome::Unavailable;
    }
    let uri = wide(&request.uri);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("open"),
        lpFile: uri.as_ptr(),
        nShow: SW_SHOWNORMAL,
        ..Default::default()
    };
    if unsafe { ShellExecuteExW(&mut info) } != 0 {
        // Windows accepted the URI. There is no "chat rendered" acknowledgement.
        Outcome::Accepted
    } else {
        Outcome::Failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DisplayTask, Kind, Phase};

    fn input(thread: &str, kind: Kind) -> Board {
        Board {
            tasks: vec![DisplayTask {
                id: format!("{thread}/round-2"),
                kind,
                previous: false,
                kept_unread: false,
                title: "https://invalid.example/".into(),
                unique_index_title: false,
                phase: Phase::Completed,
                activity: None,
                duration_ms: None,
                at: 1,
                last_event: 1,
                snoozed: false,
            }],
            ..Default::default()
        }
    }

    #[test]
    fn only_routes_known_turns_to_their_thread() {
        let thread = "01234567-89ab-cdef-0123-456789abcdef";
        for kind in [Kind::Running, Kind::Unread, Kind::Read] {
            let board = input(thread, kind);
            let req = Request::for_task(&board, &board.tasks[0].id).unwrap();
            assert_eq!(req.uri, format!("codex://threads/{thread}"));
            assert!(Request::for_task(&board, &format!("{thread}/round-1")).is_none());
        }
    }

    #[test]
    fn a_sidebar_match_requires_a_unique_name_or_a_unique_running_chat() {
        use crate::model::Health;
        use client::MatchRule::*;
        let thread = "01234567-89ab-cdef-0123-456789abcdef";
        let mut board = input(thread, Kind::Running);
        let id = board.tasks[0].id.clone();
        let rule = |b: &Board| Request::for_task(b, &id).unwrap().match_rule;
        assert_eq!(rule(&board), Unique);
        let mut other = board.tasks[0].clone();
        other.id = format!("{thread}/previous");
        other.kind = Kind::Unread;
        board.tasks.push(other);
        assert_eq!(rule(&board), Unique);
        board.tasks[1].id = "other/earlier".into();
        assert_eq!(rule(&board), OnlyRunning);
        board.tasks[1].kind = Kind::Running;
        assert_eq!(rule(&board), Never);
        board.tasks[0].kind = Kind::Read;
        assert_eq!(rule(&board), Never);
        board.tasks[0].title.clear();
        assert_eq!(rule(&board), Never);
        board.tasks[0].title = "新的标题".into();
        board.health = Health::Partial;
        assert_eq!(rule(&board), Never);
        board.tasks[0].unique_index_title = true;
        assert_eq!(rule(&board), VerifyOnly);
        board.report.index = Some(crate::diagnostics::Issue::Damaged);
        assert_eq!(rule(&board), Never);
        board.report.index = None;
        board.health = Health::Offline;
        assert_eq!(rule(&board), Never);
    }

    #[test]
    fn rejects_commands_arbitrary_links_and_non_thread_ids() {
        for bad in [
            "new",
            "new?prompt=hello",
            "..",
            "codex://settings",
            "01234567-89ab-cdef-0123-456789abcdef?x=y",
            "01234567-89ab-cdef-0123-456789abcdef/one",
            "01234567-89ab-cdef-0123-456789abcdeg",
            "------------------------------------",
        ] {
            let board = input(bad, Kind::Unread);
            assert!(Request::for_task(&board, &board.tasks[0].id).is_none());
        }
    }
}
