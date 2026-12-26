//! One worker owns all read-only system subscriptions. A disabled panel
//! sleeps on its channel with no apartment, callbacks or open devices.
mod audio;
mod sensors;

use super::notifications::{Apartment, quiet_mode};
use crate::system::{Change, Preferences, Snapshot, Tracker};
use audio::Endpoint;
use std::{
    hash::RandomState,
    sync::mpsc::{self, Receiver, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows::{
    Networking::Connectivity::{NetworkInformation, NetworkStatusChangedEventHandler},
    Win32::{
        Media::Audio::{eCapture, eRender},
        System::WinRT::RO_INIT_MULTITHREADED,
    },
};

pub(super) struct Sample {
    revision: u64,
    snapshot: Snapshot,
    baseline: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Signal {
    Configure(u64, Preferences),
    Audio,
    Network,
    Power,
    Devices,
    Refresh,
    Stop,
}

pub(super) struct Panel {
    pub prefs: Preferences,
    pub tracker: Tracker,
    revision: u64,
    sender: Sender<Signal>,
    worker: Option<JoinHandle<()>>,
}

impl Panel {
    pub fn new(publish: impl Fn(Sample) + Send + 'static) -> Self {
        let (sender, receiver) = mpsc::channel();
        let signal = sender.clone();
        let worker = thread::spawn(move || monitor(receiver, signal, publish));
        Self {
            prefs: Preferences::default(),
            tracker: Tracker::default(),
            revision: 0,
            sender,
            worker: Some(worker),
        }
    }

    pub fn configure(&mut self, prefs: Preferences) {
        self.prefs = prefs;
        self.tracker = Tracker::default();
        self.revision += 1;
        let _ = self.sender.send(Signal::Configure(self.revision, prefs));
    }

    pub fn refresh(&self, reason: Signal) {
        if self.prefs.active() {
            let _ = self.sender.send(reason);
        }
    }

    pub fn accept(&mut self, sample: Sample) -> Option<Vec<Change>> {
        if sample.revision != self.revision || !self.prefs.active() {
            return None;
        }
        if sample.baseline {
            self.tracker = Tracker::default();
        }
        Some(self.tracker.observe(sample.snapshot, self.prefs))
    }

    pub fn may_alert(&self) -> bool {
        !self.prefs.follow_quiet
            || self
                .tracker
                .last
                .as_ref()
                .is_some_and(|snapshot| snapshot.quiet == Some(false))
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        let _ = self.sender.send(Signal::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct NetworkWatch(i64);

impl NetworkWatch {
    fn start(sender: Sender<Signal>) -> Option<Self> {
        let callback = NetworkStatusChangedEventHandler::new(move |_| {
            let _ = sender.send(Signal::Network);
            Ok(())
        });
        NetworkInformation::NetworkStatusChanged(&callback)
            .ok()
            .map(Self)
    }
}

impl Drop for NetworkWatch {
    fn drop(&mut self) {
        let _ = NetworkInformation::RemoveNetworkStatusChanged(self.0);
    }
}

#[derive(Default)]
struct Dirty {
    audio: bool,
    devices: bool,
    power: bool,
    network: bool,
    full: bool,
}

struct Session {
    revision: u64,
    prefs: Preferences,
    salt: RandomState,
    render: Option<Endpoint>,
    capture: Option<Endpoint>,
    network_watch: Option<NetworkWatch>,
    last: Option<Snapshot>,
    checked: Instant,
    topology: Instant,
    slow: Instant,
    poll: Instant,
    // Drop all subscriptions before the apartment guard.
    _apartment: Option<Apartment>,
}

impl Session {
    fn new(revision: u64, prefs: Preferences, sender: &Sender<Signal>) -> Self {
        let apartment = Apartment::enter(RO_INIT_MULTITHREADED).ok();
        let network_watch = if prefs.network {
            NetworkWatch::start(sender.clone())
        } else {
            None
        };
        let now = Instant::now();
        Self {
            revision,
            prefs,
            salt: RandomState::new(),
            render: None,
            capture: None,
            network_watch,
            last: None,
            checked: now,
            topology: now,
            slow: now,
            poll: now,
            _apartment: apartment,
        }
    }

    fn wait(&self) -> Duration {
        // Event-driven audio. Short polling is reserved for endpoints that
        // expose their values but refuse callback registration.
        let mut next = Duration::from_secs(12).saturating_sub(self.slow.elapsed());
        if self.prefs.volume || self.prefs.microphone {
            next = next.min(Duration::from_secs(5).saturating_sub(self.topology.elapsed()));
        }
        if self.prefs.bluetooth || (self.prefs.network && self.network_watch.is_none()) {
            next = next.min(Duration::from_secs(2).saturating_sub(self.poll.elapsed()));
        }
        if self.needs_audio_poll() {
            next = next.min(Duration::from_millis(250).saturating_sub(self.checked.elapsed()));
        }
        next
    }

    fn needs_audio_poll(&self) -> bool {
        [&self.render, &self.capture]
            .into_iter()
            .flatten()
            .any(|e| !e.subscribed())
    }

    fn sample(&mut self, dirty: Dirty, sender: &Sender<Signal>) -> Option<Sample> {
        let now = Instant::now();
        let baseline =
            self.last.is_none() || now.duration_since(self.checked) > Duration::from_secs(45);
        let full =
            baseline || dirty.full || now.duration_since(self.slow) >= Duration::from_secs(12);
        let topology =
            full || dirty.devices || now.duration_since(self.topology) >= Duration::from_secs(5);
        let poll = full || now.duration_since(self.poll) >= Duration::from_secs(2);
        let mut next = self.last.clone().unwrap_or_default();
        let p = self.prefs;
        if topology {
            self.topology = now;
            if p.volume && Endpoint::bind(&mut self.render, eRender, sender, &self.salt).is_err() {
                self.render = None;
            }
            if p.microphone
                && Endpoint::bind(&mut self.capture, eCapture, sender, &self.salt).is_err()
            {
                self.capture = None;
            }
        }
        if topology || dirty.audio || self.needs_audio_poll() {
            next.volume = self.render.as_ref().and_then(Endpoint::output);
            next.microphone = self.capture.as_ref().and_then(Endpoint::muted);
            if next.volume.is_none() {
                self.render = None;
            }
            if next.microphone.is_none() {
                self.capture = None;
            }
        }
        if (p.battery || p.power) && (full || dirty.power) {
            next.power = sensors::power();
        }
        if p.network && (full || dirty.network || (poll && self.network_watch.is_none())) {
            next.network = sensors::network();
        }
        if p.usb && (full || dirty.devices) {
            next.usb = sensors::usb();
        }
        if p.bluetooth && (poll || dirty.devices) {
            next.bluetooth = sensors::bluetooth(&self.salt);
            next.bluetooth_radio = if next.bluetooth.is_none() {
                sensors::bluetooth_radio()
            } else {
                None
            };
        }
        if poll {
            self.poll = now;
        }
        if full {
            self.slow = now;
        }
        self.checked = now;
        if p.follow_quiet && (full || self.last.as_ref() != Some(&next)) {
            next.quiet = quiet_mode();
        }
        if !baseline && self.last.as_ref() == Some(&next) {
            return None;
        }
        self.last = Some(next.clone());
        Some(Sample {
            revision: self.revision,
            snapshot: next,
            baseline,
        })
    }
}

fn monitor(receiver: Receiver<Signal>, signal: Sender<Signal>, publish: impl Fn(Sample)) {
    let mut session: Option<Session> = None;
    loop {
        let mut dirty = Dirty::default();
        let first = if let Some(active) = &session {
            match receiver.recv_timeout(active.wait()) {
                Ok(s) => Some(s),
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => None,
            }
        } else {
            receiver.recv().ok()
        };
        // Coalesce keyboard volume repeats and device enumeration bursts.
        for msg in first.into_iter().chain(receiver.try_iter().take(128)) {
            match msg {
                Signal::Stop => return,
                Signal::Configure(rev, prefs) => {
                    session = prefs.active().then(|| Session::new(rev, prefs, &signal));
                }
                Signal::Audio => dirty.audio = true,
                Signal::Power => dirty.power = true,
                Signal::Devices => dirty.devices = true,
                Signal::Network => dirty.network = true,
                Signal::Refresh => dirty.full = true,
            }
        }
        if let Some(active) = &mut session
            && let Some(sample) = active.sample(dirty, &signal)
        {
            publish(sample);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::system::Setting;

    #[test]
    fn stale_sensor_callbacks_cannot_reactivate_a_disabled_source() {
        let mut panel = Panel::new(|_| {});
        let mut prefs = Preferences::default();
        prefs.set(Setting::Usb, true);
        panel.prefs = prefs;
        let sample = || Sample {
            revision: 0,
            snapshot: Snapshot::default(),
            baseline: false,
        };
        assert!(panel.accept(sample()).unwrap().is_empty());
        panel.configure(Preferences::default());
        assert!(panel.accept(sample()).is_none());
        assert!(panel.tracker.last.is_none());
    }

    #[test]
    fn resume_and_quiet_mode_update_values_without_replaying_old_changes() {
        let mut panel = Panel::new(|_| {});
        panel.prefs.microphone = true;
        let sample = |baseline, muted, quiet| Sample {
            revision: 0,
            baseline,
            snapshot: Snapshot {
                microphone: Some(muted),
                quiet,
                ..Default::default()
            },
        };
        assert!(panel.accept(sample(true, true, None)).unwrap().is_empty());
        assert!(!panel.may_alert());
        assert_eq!(
            panel
                .accept(sample(false, false, Some(true)))
                .unwrap()
                .len(),
            1
        );
        assert!(!panel.may_alert());
        assert!(
            panel
                .accept(sample(false, false, Some(false)))
                .unwrap()
                .is_empty()
        );
        assert!(panel.may_alert());
        assert!(
            panel
                .accept(sample(true, true, Some(false)))
                .unwrap()
                .is_empty()
        );
        assert!(
            panel
                .accept(sample(false, true, Some(false)))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    #[ignore = "Opt-in read-only hardware check on an interactive Windows machine"]
    fn read_only_sensors() {
        let (tx, rx) = mpsc::channel();
        let mut panel = Panel::new(move |sample| {
            let _ = tx.send(sample);
        });
        let mut prefs = Preferences::default();
        prefs.set(Setting::All, true);
        panel.configure(prefs);
        for _ in 0..2 {
            let deadline = Instant::now() + Duration::from_secs(15);
            let sample = loop {
                let sample = rx
                    .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                    .expect("sensor timeout");
                if sample.revision == panel.revision {
                    break sample;
                }
            };
            let s = &sample.snapshot;
            println!(
                "available: volume={} microphone={} power={} battery_percent={} network={} bluetooth_audio={} bluetooth_radio={:?} usb={} quiet={}",
                s.volume.is_some(),
                s.microphone.is_some(),
                s.power.is_some(),
                s.power.is_some_and(|p| p.percent.is_some()),
                s.network.is_some(),
                s.bluetooth.is_some(),
                s.bluetooth_radio,
                s.usb.is_some(),
                s.quiet.is_some()
            );
            assert!(s.power.is_some() || s.network.is_some() || s.usb.is_some());
            assert!(
                panel
                    .accept(sample)
                    .is_some_and(|changes| changes.is_empty())
            );
            panel.configure(prefs);
        }
        panel.configure(Preferences::default());
        assert!(panel.tracker.last.is_none());
    }
}
