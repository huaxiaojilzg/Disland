//! The UI thread initiates consent. The monitor owns the subscription and
//! all potentially blocking reads. No WinRT handles cross into the WebView.
mod monitor;

use crate::notifications::{Inbox, Preferences};
use monitor::Monitor;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use windows::{
    UI::Notifications::Management::{
        UserNotificationListener as Listener, UserNotificationListenerAccessStatus as Access,
    },
    Win32::System::WinRT::{RO_INIT_TYPE, RoInitialize, RoUninitialize},
};
use windows_sys::Win32::{
    Storage::Packaging::Appx::GetCurrentPackageFullName,
    UI::Shell::{QUNS_ACCEPTS_NOTIFICATIONS, QUNS_APP, SHQueryUserNotificationState},
};

pub(super) struct Apartment;

impl Apartment {
    pub(super) fn enter(kind: RO_INIT_TYPE) -> windows::core::Result<Self> {
        // SAFETY: balanced on this thread by Drop, including S_FALSE.
        unsafe { RoInitialize(kind)? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

pub(crate) fn packaged() -> bool {
    let mut name = [0u16; 256];
    let mut length = name.len() as u32;
    // SAFETY: length is the buffer capacity in UTF-16 code units.
    (unsafe { GetCurrentPackageFullName(&mut length, name.as_mut_ptr()) }) == 0
        && String::from_utf16_lossy(&name).starts_with("huaxiaojilzg.Disland_")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Status {
    Off,
    Requesting,
    Connecting,
    Live,
    Polling,
    Denied,
    Cancelled,
    Unavailable,
    Interrupted,
}

impl Status {
    fn access(value: windows::core::Result<Access>) -> Self {
        match value {
            Ok(Access::Allowed) => Self::Connecting,
            Ok(Access::Denied) => Self::Denied,
            Ok(_) => Self::Cancelled,
            Err(_) => Self::Unavailable,
        }
    }
}

#[derive(Deserialize, Debug)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Action {
    Enable {},
    Disable {},
    Preview { on: bool },
    Quiet { on: bool },
    Merge { on: bool },
    Duration { seconds: u8 },
    Whitelist { on: bool },
    App { key: String, on: bool },
    ResetApps {},
    Read { key: String },
    ReadAll {},
    Dismiss { key: String },
    Retry {},
}

pub(super) enum Event {
    Access(u64, Status),
    Sample(u64, Result<Sample, Status>),
    DismissFailed(u64),
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Sample {
    inbox: Inbox,
    live: bool,
    quiet: Option<bool>,
    baseline: bool,
}

type Publish = Arc<dyn Fn(Event) + Send + Sync>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Center {
    pub prefs: Preferences,
    pub status: Status,
    packaged: bool,
    inbox: Inbox,
    quiet: Option<bool>,
    dismiss_failed: bool,
    #[serde(skip)]
    revision: u64,
    #[serde(skip)]
    session_start: u64,
    #[serde(skip)]
    monitor: Option<Monitor>,
    #[serde(skip)]
    publish: Publish,
}

impl Center {
    pub fn new(publish: impl Fn(Event) + Send + Sync + 'static) -> Self {
        Self {
            prefs: Preferences::default(),
            status: Status::Off,
            packaged: packaged(),
            inbox: Inbox::default(),
            quiet: None,
            dismiss_failed: false,
            revision: 0,
            session_start: 0,
            monitor: None,
            publish: Arc::new(publish),
        }
    }

    pub fn restore(&mut self, mut prefs: Preferences) {
        if !matches!(prefs.seconds, 2 | 4 | 6 | 8) {
            prefs.seconds = 4;
        }
        self.prefs = prefs;
        if self.prefs.enabled {
            self.start();
        }
    }

    fn start(&mut self) {
        self.revision += 1;
        self.session_start = self.revision;
        self.status = Status::Connecting;
        self.monitor = Some(Monitor::new(
            self.revision,
            self.prefs.clone(),
            self.publish.clone(),
        ));
    }

    fn stop(&mut self, status: Status) {
        self.revision += 1;
        self.monitor = None;
        self.prefs.enabled = false;
        self.status = status;
        self.inbox = Inbox::default();
        self.quiet = None;
        self.dismiss_failed = false;
    }

    fn request(&mut self) {
        // This must be started on the STA in response to an explicit user click.
        self.status = Status::Requesting;
        self.revision += 1;
        let revision = self.revision;
        let publish = self.publish.clone();
        if Listener::Current()
            .and_then(|listener| listener.RequestAccessAsync())
            .and_then(|op| {
                op.when(move |result| publish(Event::Access(revision, Status::access(result))))
            })
            .is_err()
        {
            self.status = Status::Unavailable;
        }
    }

    pub fn action(&mut self, action: Action) {
        let old = self.prefs.clone();
        match action {
            Action::Enable {} if !self.prefs.enabled && self.status != Status::Requesting => {
                self.request()
            }
            Action::Disable {} => self.stop(Status::Off),
            Action::Preview { on } => self.prefs.preview = on,
            Action::Quiet { on } => self.prefs.follow_quiet = on,
            Action::Merge { on } => self.prefs.merge = on,
            Action::Duration {
                seconds: seconds @ (2 | 4 | 6 | 8),
            } => self.prefs.seconds = seconds,
            Action::Whitelist { on } => self.prefs.whitelist = on,
            Action::App { key, on } if self.inbox.sources.contains_key(&key) => {
                self.prefs.set_source(key, on)
            }
            Action::ResetApps {} => {
                self.prefs.blocked.clear();
                self.prefs.allowed.clear();
                self.prefs.whitelist = false;
            }
            Action::Read { key } => {
                self.dismiss_failed = false;
                self.inbox.read(Some(&key));
            }
            Action::ReadAll {} => self.inbox.read(None),
            Action::Dismiss { key } => {
                self.dismiss_failed = false;
                if let Some(item) = self.inbox.items.iter().find(|it| it.key == key)
                    && let Some(monitor) = &self.monitor
                {
                    monitor.dismiss(item.id, key);
                }
            }
            Action::Retry {} if self.prefs.enabled => self.refresh(false),
            _ => {}
        }
        if old != self.prefs && self.prefs.enabled {
            self.inbox.filter(&self.prefs);
            self.revision += 1;
            if let Some(monitor) = &self.monitor {
                monitor.configure(self.revision, self.prefs.clone());
            }
        }
    }

    pub fn refresh(&self, baseline: bool) {
        if let Some(monitor) = &self.monitor {
            monitor.refresh(baseline);
        }
    }

    /// None means a stale callback or a refresh with no observable change.
    pub fn event(&mut self, event: Event) -> Option<Vec<String>> {
        let mut arrivals = Vec::new();
        match event {
            Event::Access(rev, status)
                if rev == self.revision && self.status == Status::Requesting =>
            {
                if status == Status::Connecting {
                    self.prefs.enabled = true;
                    self.start();
                } else {
                    self.stop(status);
                }
            }
            Event::Sample(rev, Ok(mut sample)) if rev == self.revision && self.prefs.enabled => {
                let status = if sample.live {
                    Status::Live
                } else {
                    Status::Polling
                };
                let baseline =
                    sample.baseline || !matches!(self.status, Status::Live | Status::Polling);
                sample.inbox.filter(&self.prefs);
                arrivals = self.inbox.sync(sample.inbox, baseline);
                self.quiet = sample.quiet;
                self.status = status;
            }
            // Permission loss ends this monitor even if a preference update
            // raced the last read. Never accept errors from a prior session.
            Event::Sample(rev, Err(status))
                if self.prefs.enabled && (self.session_start..=self.revision).contains(&rev) =>
            {
                if status == Status::Interrupted {
                    self.inbox = Inbox::default();
                    self.status = status;
                } else {
                    self.stop(status);
                }
            }
            Event::DismissFailed(rev) if rev == self.revision => self.dismiss_failed = true,
            _ => return None,
        }
        Some(arrivals)
    }

    pub fn may_alert(&self) -> bool {
        if self.prefs.follow_quiet && self.quiet != Some(false) {
            return false;
        }
        shell_allows_alerts()
    }
}

pub(super) fn quiet_mode() -> Option<bool> {
    use windows::UI::Notifications::{ToastNotificationManager, ToastNotificationMode};
    ToastNotificationManager::GetDefault()
        .and_then(|manager| manager.NotificationMode())
        .ok()
        .map(|mode| mode != ToastNotificationMode::Unrestricted)
}

pub(super) fn shell_allows_alerts() -> bool {
    let mut state = 0;
    // SAFETY: SHQueryUserNotificationState writes a single enum to this pointer.
    (unsafe { SHQueryUserNotificationState(&mut state) >= 0 })
        && matches!(state, QUNS_ACCEPTS_NOTIFICATIONS | QUNS_APP)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notifications::{Item, Source};

    fn center() -> Center {
        let mut center = Center::new(|_| panic!("synthetic events only"));
        center.prefs.enabled = true;
        center.status = Status::Connecting;
        center
    }

    fn sample(rev: u64, id: u32, live: bool) -> Event {
        let mut inbox = Inbox::default();
        inbox.sources.insert(
            "origin".into(),
            Source {
                name: "Test".into(),
                icon: None,
                on: true,
            },
        );
        inbox.items.push(Item {
            id,
            key: id.to_string(),
            source: "origin".into(),
            at: id as i64,
            title: "synthetic".into(),
            body: "sensitive".into(),
            unread: false,
        });
        Event::Sample(
            rev,
            Ok(Sample {
                inbox,
                live,
                quiet: Some(true),
                baseline: false,
            }),
        )
    }

    #[test]
    fn no_replay_when_connecting_or_recovering_and_no_preview_by_default() {
        let mut service = center();
        assert_eq!(service.event(sample(0, 1, false)), Some(vec![]));
        assert_eq!(service.status, Status::Polling);
        assert!(!service.may_alert());
        assert!(service.inbox.items[0].title.is_empty());
        assert_eq!(
            service.event(sample(0, 2, false)),
            Some(vec!["2".to_string()])
        );
        assert!(service.inbox.items[0].unread);
        service.event(Event::Sample(0, Err(Status::Interrupted)));
        assert!(service.inbox.items.is_empty());
        assert_eq!(service.event(sample(0, 3, true)), Some(vec![]));
        assert_eq!(service.status, Status::Live);
        assert!(!service.inbox.items[0].unread);
    }

    #[test]
    fn privacy_change_and_permission_revocation_win_over_inflight_samples() {
        let mut service = center();
        service.prefs.preview = true;
        service.event(sample(0, 1, true));
        assert_eq!(service.inbox.items[0].title, "synthetic");
        service.action(Action::Preview { on: false });
        assert!(service.inbox.items[0].title.is_empty());
        assert!(service.event(sample(0, 2, true)).is_none());
        assert!(
            !serde_json::to_string(&service)
                .unwrap()
                .contains("sensitive")
        );
        service.event(Event::Sample(0, Err(Status::Denied)));
        assert!(!service.prefs.enabled && service.inbox.sources.is_empty());
        assert!(service.event(sample(1, 3, true)).is_none());
        assert_eq!(service.status, Status::Denied);
    }

    #[test]
    fn only_user_selected_sources_and_valid_durations_are_accepted() {
        let mut service = center();
        service.event(sample(0, 1, true));
        service.action(Action::Duration { seconds: 255 });
        assert_eq!(service.prefs.seconds, 4);
        service.action(Action::App {
            key: "unknown".into(),
            on: false,
        });
        assert!(service.prefs.blocked.is_empty());
        service.action(Action::App {
            key: "origin".into(),
            on: false,
        });
        assert!(service.inbox.items.is_empty());
        assert!(!service.inbox.sources["origin"].on);
        service.action(Action::Disable {});
        assert!(
            service
                .event(Event::Access(0, Status::Connecting))
                .is_none()
        );
        assert!(service.inbox.sources.is_empty() && !service.prefs.enabled);
        assert_eq!(Status::access(Ok(Access::Denied)), Status::Denied);
        assert_eq!(Status::access(Ok(Access::Unspecified)), Status::Cancelled);
    }
}
