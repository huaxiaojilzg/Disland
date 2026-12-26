//! The system panel is opt-in. Only switch values are written to the profile.
use serde::{Deserialize, Serialize, Serializer};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub volume: bool,
    pub microphone: bool,
    pub power: bool,
    pub battery: bool,
    pub network: bool,
    pub bluetooth: bool,
    pub usb: bool,
    pub follow_quiet: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            volume: false,
            microphone: false,
            power: false,
            battery: false,
            network: false,
            bluetooth: false,
            usb: false,
            follow_quiet: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Setting {
    Volume,
    Microphone,
    Power,
    Battery,
    Network,
    Bluetooth,
    Usb,
    FollowQuiet,
    All,
}

impl Preferences {
    pub fn set(&mut self, setting: Setting, on: bool) {
        match setting {
            Setting::Volume => self.volume = on,
            Setting::Microphone => self.microphone = on,
            Setting::Power => self.power = on,
            Setting::Battery => self.battery = on,
            Setting::Network => self.network = on,
            Setting::Bluetooth => self.bluetooth = on,
            Setting::Usb => self.usb = on,
            Setting::FollowQuiet => self.follow_quiet = on,
            Setting::All => {
                self.volume = on;
                self.microphone = on;
                self.power = on;
                self.battery = on;
                self.network = on;
                self.bluetooth = on;
                self.usb = on;
            }
        }
    }

    pub fn active(self) -> bool {
        self.volume
            || self.microphone
            || self.power
            || self.battery
            || self.network
            || self.bluetooth
            || self.usb
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Volume {
    pub percent: u8,
    pub muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Power {
    pub plugged: Option<bool>,
    pub percent: Option<u8>,
    pub charging: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Network {
    Offline,
    Local,
    Wifi,
    WifiLocal,
    Ethernet,
    Cellular,
    Internet,
}

pub type Devices = BTreeSet<u64>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BluetoothRadio {
    Off,
    Disabled,
    On,
}

// Native keys only distinguish swaps and composite devices within this process.
// Never pass the keys, device names or addresses to the browser.
fn device_count<S: Serializer>(devices: &Option<Devices>, output: S) -> Result<S::Ok, S::Error> {
    devices.as_ref().map(Devices::len).serialize(output)
}

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize)]
pub struct Snapshot {
    pub volume: Option<Volume>,
    pub microphone: Option<bool>,
    pub power: Option<Power>,
    pub network: Option<Network>,
    #[serde(serialize_with = "device_count")]
    pub bluetooth: Option<Devices>,
    // Only used when classic audio enumeration cannot produce a device count.
    #[serde(rename = "bluetoothRadio", skip_serializing_if = "Option::is_none")]
    pub bluetooth_radio: Option<BluetoothRadio>,
    #[serde(serialize_with = "device_count")]
    pub usb: Option<Devices>,
    pub quiet: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub kind: Setting,
    pub added: usize,
    pub removed: usize,
}

impl Change {
    fn new(kind: Setting) -> Self {
        Self {
            kind,
            added: 0,
            removed: 0,
        }
    }
}

#[derive(Default)]
pub struct Tracker {
    pub last: Option<Snapshot>,
    low: bool,
}

impl Tracker {
    /// Missing sensors, startup, preference changes and resume establish a
    /// baseline. Only a transition between two valid readings emits an alert.
    pub fn observe(&mut self, next: Snapshot, prefs: Preferences) -> Vec<Change> {
        let mut changes = Vec::new();
        let previous = self.last.replace(next);
        let now = self.last.as_ref().expect("snapshot just set");
        let old = previous.as_ref();
        let old_ac = old.and_then(|s| s.power?.plugged);
        let ac = now.power.and_then(|p| p.plugged);
        let percent = now.power.and_then(|p| p.percent);
        let battery_low = match (ac, percent) {
            (Some(false), Some(n)) => n <= 20 || (self.low && n < 25),
            _ => false,
        };
        let entered_low = battery_low && !self.low;
        self.low = battery_low;
        let Some(old) = old else { return changes };
        if prefs.battery
            && entered_low
            && old_ac.is_some()
            && old.power.and_then(|p| p.percent).is_some()
        {
            changes.push(Change::new(Setting::Battery));
        } else if prefs.power && changed(old_ac, ac) {
            changes.push(Change::new(Setting::Power));
        }
        if prefs.volume && changed(old.volume, now.volume) {
            changes.push(Change::new(Setting::Volume));
        }
        if prefs.microphone && changed(old.microphone, now.microphone) {
            changes.push(Change::new(Setting::Microphone));
        }
        if prefs.network && changed(old.network, now.network) {
            changes.push(Change::new(Setting::Network));
        }
        for (enabled, kind, before, after) in [
            (
                prefs.bluetooth,
                Setting::Bluetooth,
                &old.bluetooth,
                &now.bluetooth,
            ),
            (prefs.usb, Setting::Usb, &old.usb, &now.usb),
        ] {
            if enabled
                && let (Some(a), Some(b)) = (before, after)
                && a != b
            {
                changes.push(Change {
                    kind,
                    added: b.difference(a).count(),
                    removed: a.difference(b).count(),
                });
            }
        }
        changes
    }
}

fn changed<T: PartialEq>(old: Option<T>, new: Option<T>) -> bool {
    matches!((old, new), (Some(a), Some(b)) if a != b)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Preferences {
        let mut prefs = Preferences::default();
        prefs.set(Setting::All, true);
        prefs
    }

    fn snapshot(n: u8) -> Snapshot {
        Snapshot {
            volume: Some(Volume {
                percent: n,
                muted: false,
            }),
            microphone: Some(false),
            power: Some(Power {
                plugged: Some(false),
                percent: Some(n),
                charging: false,
            }),
            network: Some(Network::Wifi),
            usb: Some(Devices::from([987654321])),
            bluetooth: Some(Devices::new()),
            bluetooth_radio: None,
            quiet: Some(false),
        }
    }

    #[test]
    fn opt_in_and_settings_do_not_record_sensor_data() {
        let mut prefs: Preferences = serde_json::from_str("{}").unwrap();
        assert!(!prefs.active() && prefs.follow_quiet);
        prefs.set(Setting::Network, true);
        assert!(prefs.active() && !prefs.microphone);
        prefs.set(Setting::FollowQuiet, false);
        prefs.set(Setting::All, false);
        assert!(!prefs.active() && !prefs.follow_quiet);
        let json = serde_json::to_string(&snapshot(90)).unwrap();
        assert!(json.contains(r#""usb":1"#) && !json.contains("987654321"));
        assert!(!serde_json::to_string(&prefs).unwrap().contains("percent"));
    }

    #[test]
    fn no_replay_on_startup_recovery_or_unchanged_readings() {
        let mut track = Tracker::default();
        for next in [
            snapshot(18),
            snapshot(18),
            Snapshot::default(),
            snapshot(40),
        ] {
            assert!(track.observe(next, all()).is_empty());
        }
        assert!(
            track
                .observe(snapshot(10), Preferences::default())
                .is_empty()
        );
        assert!(track.observe(snapshot(10), all()).is_empty());
    }

    #[test]
    fn low_battery_only_on_discharge_and_rearmed_after_charging_or_recovery() {
        let mut prefs = all();
        prefs.volume = false;
        let mut track = Tracker::default();
        let mut step = |n, plugged| {
            let mut next = snapshot(n);
            next.power.as_mut().unwrap().plugged = plugged;
            track
                .observe(next, prefs)
                .into_iter()
                .map(|c| c.kind)
                .collect::<Vec<_>>()
        };
        assert!(step(21, Some(false)).is_empty());
        assert_eq!(step(20, Some(false)), [Setting::Battery]);
        assert!(step(22, Some(false)).is_empty());
        assert!(step(19, Some(false)).is_empty());
        assert!(step(25, Some(false)).is_empty());
        assert_eq!(step(18, Some(false)), [Setting::Battery]);
        assert_eq!(step(17, Some(true)), [Setting::Power]);
        assert!(step(16, Some(true)).is_empty());
        assert_eq!(step(16, Some(false)), [Setting::Battery]);
        assert!(step(16, None).is_empty());
        assert!(step(17, Some(false)).is_empty());
    }

    #[test]
    fn radio_off_is_not_an_audio_disconnect_or_a_reconnection() {
        let mut tracker = Tracker::default();
        let mut on = snapshot(64);
        on.bluetooth = Some(Devices::from([1024]));
        let mut off = on.clone();
        off.bluetooth = None;
        off.bluetooth_radio = Some(BluetoothRadio::Off);
        let json = serde_json::to_value(&off).unwrap();
        assert_eq!(json["bluetoothRadio"], "off");
        assert!(json["bluetooth"].is_null());
        for value in [on.clone(), off, on] {
            assert!(tracker.observe(value, all()).is_empty());
        }
    }

    #[test]
    fn mute_network_and_device_swaps_have_independent_switches() {
        let mut track = Tracker::default();
        let mut next = snapshot(75);
        track.observe(next.clone(), all());
        next.volume.as_mut().unwrap().muted = true;
        next.microphone = Some(true);
        next.network = Some(Network::Offline);
        next.bluetooth = Some(Devices::from([1, 2]));
        next.usb = Some(Devices::from([7]));
        let mut prefs = all();
        prefs.set(Setting::Microphone, false);
        let changes = track.observe(next.clone(), prefs);
        assert_eq!(
            changes.iter().map(|c| c.kind).collect::<Vec<_>>(),
            [
                Setting::Volume,
                Setting::Network,
                Setting::Bluetooth,
                Setting::Usb
            ]
        );
        assert_eq!((changes[2].added, changes[2].removed), (2, 0));
        assert_eq!((changes[3].added, changes[3].removed), (1, 1));
        next.microphone = Some(false);
        next.usb = None;
        next.bluetooth = Some(Devices::new());
        let changes = track.observe(next, all());
        assert_eq!(changes[0].kind, Setting::Microphone);
        assert_eq!(changes[1].removed, 2);
        assert_eq!(changes.len(), 2);
    }
}
