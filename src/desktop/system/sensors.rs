//! Read-only sensors. No active Bluetooth discovery, location request, SSID,
//! hardware serial number, microphone samples or user notification access.
use crate::system::{BluetoothRadio, Devices, Network, Power};
use std::{
    hash::{BuildHasher, RandomState},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows::{
    Devices::Radios::{Radio, RadioKind, RadioState},
    Networking::Connectivity::{NetworkConnectivityLevel as Level, NetworkInformation},
    Win32::Foundation::E_POINTER,
};
use windows_future::AsyncStatus;
use windows_sys::Win32::{
    Devices::{Bluetooth::*, DeviceAndDriverInstallation::*, Usb::GUID_DEVINTERFACE_USB_DEVICE},
    Foundation::{CloseHandle, ERROR_NO_MORE_ITEMS, GetLastError},
    System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
};

pub(super) fn power() -> Option<Power> {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: Windows writes exactly one initialized status record.
    (unsafe { GetSystemPowerStatus(&mut status) } != 0).then(|| decode_power(status))
}

fn decode_power(status: SYSTEM_POWER_STATUS) -> Power {
    let battery = status.BatteryFlag & 128 == 0 && status.BatteryLifePercent <= 100;
    Power {
        plugged: match status.ACLineStatus {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        },
        percent: battery.then_some(status.BatteryLifePercent),
        charging: battery && status.BatteryFlag & 8 != 0,
    }
}

pub(super) fn network() -> Option<Network> {
    // A successful WinRT call with no preferred profile returns a null
    // interface (E_POINTER in windows-rs). Other errors are not a disconnect.
    let profile = match NetworkInformation::GetInternetConnectionProfile() {
        Ok(p) => p,
        Err(e) if e.code() == E_POINTER => return Some(Network::Offline),
        Err(_) => return None,
    };
    let level = profile.GetNetworkConnectivityLevel().ok()?;
    if level == Level::None {
        return Some(Network::Offline);
    }
    let online = level == Level::InternetAccess;
    Some(if profile.IsWlanConnectionProfile().ok()? {
        if online {
            Network::Wifi
        } else {
            Network::WifiLocal
        }
    } else if !online {
        Network::Local
    } else if profile.IsWwanConnectionProfile().unwrap_or(false) {
        Network::Cellular
    } else if profile
        .NetworkAdapter()
        .and_then(|a| a.IanaInterfaceType())
        .ok()
        == Some(6)
    {
        Network::Ethernet
    } else {
        Network::Internet
    })
}

pub(super) fn usb() -> Option<Devices> {
    // Enumerate the USB device interface, not each function (e.g. a keyboard
    // with media keys). DevInst is a local devnode, not its instance path.
    // SAFETY: all buffer sizes match their Win32 types. The device list is
    // destroyed on both enumeration failure and successful completion.
    unsafe {
        let list = SetupDiGetClassDevsW(
            &GUID_DEVINTERFACE_USB_DEVICE,
            null(),
            null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if list == -1 {
            return None;
        }
        let mut devices = Devices::new();
        let mut info = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        let mut index = 0;
        while SetupDiEnumDeviceInfo(list, index, &mut info) != 0 {
            devices.insert(u64::from(info.DevInst));
            index += 1;
        }
        let complete = GetLastError() == ERROR_NO_MORE_ITEMS;
        SetupDiDestroyDeviceInfoList(list);
        complete.then_some(devices)
    }
}

// A powered-off adapter disappears from BluetoothFindFirstRadio. Only query
// its power state when classic enumeration fails. Don't request control of it.
pub(super) fn bluetooth_radio() -> Option<BluetoothRadio> {
    let op = Radio::GetRadiosAsync().ok()?;
    let deadline = Instant::now() + Duration::from_millis(250);
    while op.Status().ok()? == AsyncStatus::Started {
        if Instant::now() >= deadline {
            let _ = op.Cancel();
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let radios = op.GetResults().ok()?;
    let mut state = None;
    for index in 0..radios.Size().ok()? {
        let radio = radios.GetAt(index).ok()?;
        if radio.Kind().ok()? != RadioKind::Bluetooth {
            continue;
        }
        match radio.State().ok()? {
            RadioState::On => return Some(BluetoothRadio::On),
            RadioState::Off => state = Some(BluetoothRadio::Off),
            RadioState::Disabled => {
                state.get_or_insert(BluetoothRadio::Disabled);
            }
            _ => return None,
        }
    }
    state
}

fn audio_class(class: u32) -> bool {
    let major = (class & COD_MAJOR_MASK) >> 8;
    let minor = (class & COD_MINOR_MASK) >> COD_MINOR_BIT_OFFSET;
    major == COD_MAJOR_AUDIO
        && matches!(
            minor,
            COD_AUDIO_MINOR_HEADSET
                | COD_AUDIO_MINOR_HANDS_FREE
                | COD_AUDIO_MINOR_HEADSET_HANDS_FREE
                | COD_AUDIO_MINOR_HEADPHONES
                | COD_AUDIO_MINOR_LOUDSPEAKER
                | COD_AUDIO_MINOR_PORTABLE_AUDIO
                | COD_AUDIO_MINOR_CAR_AUDIO
                | COD_AUDIO_MINOR_HIFI_AUDIO
                | COD_AUDIO_MINOR_UNCLASSIFIED
        )
}

pub(super) fn bluetooth(salt: &RandomState) -> Option<Devices> {
    // Check that a radio exists first: a missing adapter is not equivalent
    // to all headphones disconnecting. A null search radio covers all radios.
    let params = BLUETOOTH_FIND_RADIO_PARAMS {
        dwSize: size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32,
    };
    let search = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnConnected: 1,
        fIssueInquiry: 0,
        ..Default::default()
    };
    let mut item = BLUETOOTH_DEVICE_INFO {
        dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
        ..Default::default()
    };
    let mut devices = Devices::new();
    // SAFETY: use the documented sizes and corresponding close functions.
    // The address union contains an initialized 64-bit Bluetooth address.
    unsafe {
        let mut radio = null_mut();
        let radios = BluetoothFindFirstRadio(&params, &mut radio);
        if radios.is_null() {
            return None;
        }
        CloseHandle(radio);
        BluetoothFindRadioClose(radios);
        let handle = BluetoothFindFirstDevice(&search, &mut item);
        if handle.is_null() {
            return (GetLastError() == ERROR_NO_MORE_ITEMS).then_some(devices);
        }
        loop {
            if item.fConnected != 0 && audio_class(item.ulClassofDevice) {
                devices.insert(salt.hash_one(item.Address.Anonymous.ullLong));
            }
            if BluetoothFindNextDevice(handle, &mut item) == 0 {
                break;
            }
        }
        let complete = GetLastError() == ERROR_NO_MORE_ITEMS;
        BluetoothFindDeviceClose(handle);
        complete.then_some(devices)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_or_absent_battery_never_becomes_a_low_percent_reading() {
        let mut status = SYSTEM_POWER_STATUS {
            ACLineStatus: 255,
            BatteryFlag: 128,
            BatteryLifePercent: 0,
            ..Default::default()
        };
        assert_eq!(
            decode_power(status),
            Power {
                plugged: None,
                percent: None,
                charging: false
            }
        );
        status.BatteryFlag = 255;
        status.BatteryLifePercent = 255;
        assert_eq!(decode_power(status).percent, None);
        status.ACLineStatus = 1;
        status.BatteryFlag = 8;
        status.BatteryLifePercent = 63;
        assert_eq!(
            decode_power(status),
            Power {
                plugged: Some(true),
                percent: Some(63),
                charging: true
            }
        );
    }

    #[test]
    fn only_bluetooth_audio_classes_trigger_headset_alerts() {
        assert!(audio_class(0x240418)); // headphones with service bits
        assert!(audio_class(0x0404)); // wearable headset
        assert!(audio_class(0x0414)); // loudspeaker
        assert!(!audio_class(0x0430)); // video camera
        assert!(!audio_class(0x0204)); // phone
        assert!(!audio_class(0x0540)); // keyboard
    }
}
