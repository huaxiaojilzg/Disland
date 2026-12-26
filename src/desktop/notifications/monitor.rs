use super::{
    Access, Apartment, Event, Inbox, Inspection, Listener, Preferences, Publish, Sample, Status,
};
use crate::notifications::{Item, Source};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    ApplicationModel::AppDisplayInfo,
    Foundation::{Size, TypedEventHandler},
    Security::Cryptography::{Core::HashAlgorithmProvider, CryptographicBuffer},
    Storage::Streams::{Buffer, InputStreamOptions},
    UI::Notifications::{
        KnownNotificationBindings, NotificationKinds, UserNotification,
        UserNotificationChangedEventArgs,
    },
    Win32::{Foundation::E_ABORT, System::WinRT::RO_INIT_MULTITHREADED},
    core::{Result, h},
};
use windows_future::AsyncStatus;

enum Message {
    Refresh(bool),
    Configure(u64, Preferences),
    Inspect(u32, String, u32),
    Dismiss(u32, String, String, String),
    Stop,
}

pub struct Monitor {
    sender: mpsc::Sender<Message>,
    stopping: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Monitor {
    pub fn new(rev: u64, prefs: Preferences, publish: Publish) -> Self {
        let (sender, receiver) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = stopping.clone();
        let signal = sender.clone();
        let worker = thread::spawn(move || {
            let Ok(_apartment) = Apartment::enter(RO_INIT_MULTITHREADED) else {
                publish(Event::Sample(rev, Err(Status::Unavailable)));
                return;
            };
            let Ok(listener) = Listener::Current() else {
                publish(Event::Sample(rev, Err(Status::Unavailable)));
                return;
            };
            let status = Status::access(listener.GetAccessStatus());
            if status != Status::Connecting {
                publish(Event::Sample(rev, Err(status)));
                return;
            }
            let changed = TypedEventHandler::<Listener, UserNotificationChangedEventArgs>::new(
                move |_, _| {
                    let _ = signal.send(Message::Refresh(false));
                    Ok(())
                },
            );
            // Some unpackaged hosts support enumeration but reject event subscription.
            let token = listener.NotificationChanged(&changed).ok();
            let mut session = Session {
                listener: &listener,
                rev,
                prefs,
                live: token.is_some(),
                sources: BTreeMap::new(),
                stop: &stop,
                publish,
            };
            session.run(receiver);
            if let Some(token) = token {
                let _ = listener.RemoveNotificationChanged(token);
            }
        });
        Self {
            sender,
            stopping,
            worker: Some(worker),
        }
    }

    pub fn configure(&self, rev: u64, prefs: Preferences) {
        let _ = self.sender.send(Message::Configure(rev, prefs));
    }

    pub fn inspect(&self, id: u32, key: String, request: u32) {
        let _ = self.sender.send(Message::Inspect(id, key, request));
    }

    pub fn dismiss(&self, id: u32, key: String, title: String, body: String) {
        let _ = self.sender.send(Message::Dismiss(id, key, title, body));
    }

    pub fn refresh(&self, baseline: bool) {
        let _ = self.sender.send(Message::Refresh(baseline));
    }
}

impl Drop for Monitor {
    fn drop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        let _ = self.sender.send(Message::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

// Bounded waits on the MTA only. Both IAsyncOperation and
// IAsyncOperationWithProgress support this cancellation protocol.
macro_rules! wait {
    ($operation:expr, $stop:expr, $ms:expr) => {{
        let op = $operation?;
        let limit = Instant::now() + Duration::from_millis($ms);
        while op.Status()? == AsyncStatus::Started {
            if $stop.load(Ordering::Acquire) || Instant::now() >= limit {
                let _ = op.Cancel();
                return Err(E_ABORT.into());
            }
            thread::sleep(Duration::from_millis(8));
        }
        op.GetResults()?
    }};
}

struct Session<'a> {
    listener: &'a Listener,
    rev: u64,
    prefs: Preferences,
    live: bool,
    sources: BTreeMap<String, Source>,
    stop: &'a AtomicBool,
    publish: Publish,
}

impl Session<'_> {
    fn authorized(&self) -> bool {
        matches!(self.listener.GetAccessStatus(), Ok(Access::Allowed))
    }

    fn run(&mut self, receiver: mpsc::Receiver<Message>) {
        let mut baseline = true;
        let mut previous: Option<std::result::Result<Sample, Status>> = None;
        let mut last_read = Instant::now();
        let mut first = true;
        while !self.stop.load(Ordering::Acquire) {
            if !first {
                match receiver.recv_timeout(Duration::from_secs(2)) {
                    Ok(message) => {
                        // Drain bursts of callbacks into one snapshot, keeping
                        // configuration and explicit removal commands in order.
                        for msg in std::iter::once(message).chain(receiver.try_iter().take(128)) {
                            match msg {
                                Message::Stop => return,
                                Message::Refresh(reset) => baseline |= reset,
                                Message::Configure(rev, prefs) => {
                                    self.rev = rev;
                                    self.prefs = prefs;
                                    baseline = true;
                                    previous = None;
                                }
                                Message::Inspect(id, key, request) => {
                                    let (title, body) =
                                        self.verified_text(id, &key).unwrap_or_default();
                                    (self.publish)(Event::Inspected(
                                        self.rev,
                                        Inspection {
                                            key,
                                            request,
                                            title,
                                            body,
                                        },
                                    ));
                                }
                                Message::Dismiss(id, key, title, body) => {
                                    let success = self.verified_text(id, &key)
                                        == Some((title, body))
                                        && self.listener.RemoveNotification(id).is_ok();
                                    (self.publish)(Event::Dismissed(self.rev, key, success));
                                }
                            }
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // Re-check permission even if no events have fired.
                        if self.live
                            && last_read.elapsed() < Duration::from_secs(20)
                            && self.authorized()
                            && previous.as_ref().is_some_and(std::result::Result::is_ok)
                        {
                            continue;
                        }
                    }
                }
            }
            first = false;
            if !self.authorized() {
                (self.publish)(Event::Sample(self.rev, Err(Status::Denied)));
                return;
            }
            let result = self
                .snapshot(baseline || last_read.elapsed() > Duration::from_secs(45))
                .map_err(|_| Status::Interrupted);
            if self.stop.load(Ordering::Acquire) {
                return;
            }
            if !self.authorized() {
                (self.publish)(Event::Sample(self.rev, Err(Status::Denied)));
                return;
            }
            baseline = result.is_err();
            last_read = Instant::now();
            if let Some(Ok(sample)) = &mut previous {
                sample.baseline = false;
            }
            if previous.as_ref() != Some(&result) {
                (self.publish)(Event::Sample(self.rev, result.clone()));
                previous = Some(result);
            }
        }
    }

    fn verified_text(&self, id: u32, expected: &str) -> Option<(String, String)> {
        // The id comes from the native inbox. Windows may already have reused it.
        if self.stop.load(Ordering::Acquire) || !self.authorized() {
            return None;
        }
        let item = self.listener.GetNotification(id).ok()?;
        let origin = origin(&item).ok()?;
        if !self.prefs.accepts(&origin.app) || origin.key != expected {
            return None;
        }
        let content = text(&item).ok()?;
        (!self.stop.load(Ordering::Acquire) && self.authorized()).then_some(content)
    }

    fn snapshot(&mut self, baseline: bool) -> Result<Sample> {
        let rows = wait!(
            self.listener
                .GetNotificationsAsync(NotificationKinds::Toast),
            self.stop,
            4000
        );
        let mut inbox = Inbox::default();
        let mut icons = 0;
        for index in 0..rows.Size()? {
            if self.stop.load(Ordering::Acquire) {
                return Err(E_ABORT.into());
            }
            let Ok(row) = rows.GetAt(index) else { continue };
            let Ok(origin) = origin(&row) else { continue };
            let on = self.prefs.accepts(&origin.app);
            let source = self.sources.entry(origin.app.clone()).or_insert_with(|| {
                let icon = if icons < 12 {
                    icons += 1;
                    origin
                        .display
                        .as_ref()
                        .and_then(|display| icon(display, self.stop).ok())
                } else {
                    None
                };
                Source {
                    name: origin.name,
                    icon,
                    on,
                }
            });
            source.on = on;
            if !on {
                continue;
            }
            let (title, body) = if self.prefs.preview {
                text(&row).unwrap_or_default()
            } else {
                Default::default()
            };
            inbox.items.push(Item {
                id: origin.id,
                key: origin.key,
                source: origin.app,
                at: origin.at,
                title,
                body,
                version: 0,
                unread: false,
            });
        }
        // Keep the in-session directory for unmuting previously seen senders.
        inbox.sources = self.sources.clone();
        let quiet = super::quiet_mode();
        Ok(Sample {
            inbox,
            live: self.live,
            quiet,
            baseline,
        })
    }
}

struct Origin {
    id: u32,
    app: String,
    name: String,
    display: Option<AppDisplayInfo>,
    key: String,
    at: i64,
}

fn origin(row: &UserNotification) -> Result<Origin> {
    let id = row.Id()?;
    let ticks = row.CreationTime()?.UniversalTime;
    let info = row.AppInfo().ok();
    let display = info.as_ref().and_then(|i| i.DisplayInfo().ok());
    let name = display
        .as_ref()
        .and_then(|d| d.DisplayName().ok())
        .map(|s| clean(&s.to_string_lossy(), 96))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Windows".into());
    let model = info
        .and_then(|i| i.AppUserModelId().ok())
        .map(|s| s.to_string_lossy())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| format!("display:{name}"));
    // Some desktop AUMIDs contain full file paths. Never persist or send those.
    let bytes = CryptographicBuffer::CreateFromByteArray(model.as_bytes())?;
    let digest = HashAlgorithmProvider::OpenAlgorithm(h!("SHA256"))?.HashData(&bytes)?;
    let app = CryptographicBuffer::EncodeToHexString(&digest)?.to_string_lossy();
    let key = format!("{app}-{id}-{ticks}");
    let at = ticks / 10_000 - 11_644_473_600_000;
    Ok(Origin {
        id,
        app,
        name,
        display,
        key,
        at,
    })
}

fn clean(value: &str, max: usize) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .filter(|ch| {
            !ch.is_control() && !matches!(ch, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(max)
        .collect()
}

fn text(row: &UserNotification) -> Result<(String, String)> {
    let binding = row
        .Notification()?
        .Visual()?
        .GetBinding(&KnownNotificationBindings::ToastGeneric()?)?;
    let lines = binding.GetTextElements()?;
    let mut parts = (0..lines.Size()?.min(8)).filter_map(|i| {
        lines
            .GetAt(i)
            .and_then(|line| line.Text())
            .ok()
            .map(|s| s.to_string_lossy())
    });
    let title = clean(&parts.next().unwrap_or_default(), 120);
    let body = clean(&parts.collect::<Vec<_>>().join(" "), 420);
    Ok((title, body))
}

fn icon(display: &AppDisplayInfo, stop: &AtomicBool) -> Result<String> {
    let reference = display.GetLogo(Size {
        Width: 32.0,
        Height: 32.0,
    })?;
    let stream = wait!(reference.OpenReadAsync(), stop, 300);
    let size = stream.Size()?;
    if !(8..=32_768).contains(&size) {
        return Err(E_ABORT.into());
    }
    let buffer = Buffer::Create(size as u32)?;
    let data = wait!(
        stream.ReadAsync(&buffer, size as u32, InputStreamOptions::None),
        stop,
        300
    );
    let mut bytes = windows::core::Array::new();
    CryptographicBuffer::CopyToByteArray(&data, &mut bytes)?;
    let kind = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        "jpeg"
    } else {
        return Err(E_ABORT.into());
    };
    let payload = CryptographicBuffer::EncodeToBase64String(&data)?;
    Ok(format!("data:image/{kind};base64,{payload}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_text_is_limited_by_char_and_ignores_directional_overrides() {
        assert_eq!(clean("  会议 \r\n\u{202e}👋a\0b ", 5), "会议 👋a");
    }
}
