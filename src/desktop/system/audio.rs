//! Subscribe to default endpoints. The callback never blocks on the UI,
//! touches the endpoint, accesses audio samples or changes the volume.
use super::Signal;
use crate::system::Volume;
use std::{
    hash::{BuildHasher, RandomState},
    sync::mpsc::Sender,
};
use windows::{
    Win32::{
        Media::Audio::{
            AUDIO_VOLUME_NOTIFICATION_DATA, EDataFlow,
            Endpoints::{
                IAudioEndpointVolume, IAudioEndpointVolumeCallback,
                IAudioEndpointVolumeCallback_Impl,
            },
            IMMDeviceEnumerator, MMDeviceEnumerator, eConsole,
        },
        System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
    },
    core::{Result, implement},
};

#[implement(IAudioEndpointVolumeCallback)]
struct Changed(Sender<Signal>);

impl IAudioEndpointVolumeCallback_Impl for Changed_Impl {
    fn OnNotify(&self, _: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let _ = self.0.send(Signal::Audio);
        Ok(())
    }
}

pub(super) struct Endpoint {
    id: u64,
    volume: IAudioEndpointVolume,
    callback: Option<IAudioEndpointVolumeCallback>,
}

impl Endpoint {
    /// Re-check the device on topology changes and at a low idle rate. An
    /// unchanged endpoint keeps its existing callback for the whole session.
    pub fn bind(
        slot: &mut Option<Self>,
        flow: EDataFlow,
        signal: &Sender<Signal>,
        salt: &RandomState,
    ) -> Result<()> {
        // SAFETY: the monitor owns a COM apartment. The default device's
        // GetId result is a CoTaskMem-allocated, null-terminated wide string.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = devices.GetDefaultAudioEndpoint(flow, eConsole)?;
            let ptr = device.GetId()?;
            let id = salt.hash_one(ptr.as_wide());
            CoTaskMemFree(Some(ptr.0.cast()));
            if slot
                .as_ref()
                .is_some_and(|current| current.id == id && current.callback.is_some())
            {
                return Ok(());
            }
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            let changed: IAudioEndpointVolumeCallback = Changed(signal.clone()).into();
            let callback = volume
                .RegisterControlChangeNotify(&changed)
                .ok()
                .map(|()| changed);
            *slot = Some(Self {
                id,
                volume,
                callback,
            });
        }
        Ok(())
    }

    pub fn subscribed(&self) -> bool {
        self.callback.is_some()
    }

    pub fn muted(&self) -> Option<bool> {
        // SAFETY: all endpoint operations run on the owning MTA thread.
        unsafe { self.volume.GetMute().ok().map(|flag| flag.as_bool()) }
    }

    pub fn output(&self) -> Option<Volume> {
        let level = unsafe { self.volume.GetMasterVolumeLevelScalar().ok()? };
        if !level.is_finite() {
            return None;
        }
        Some(Volume {
            percent: (level.clamp(0.0, 1.0) * 100.0).round() as u8,
            muted: self.muted()?,
        })
    }
}

impl Drop for Endpoint {
    fn drop(&mut self) {
        if let Some(callback) = self.callback.take() {
            // SAFETY: unbind on the owning worker, outside the callback and
            // before releasing either COM interface.
            let _ = unsafe { self.volume.UnregisterControlChangeNotify(&callback) };
        }
    }
}
