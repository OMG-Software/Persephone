//! PERSEPHONE PATCH (ADR-0043 amendment of 2026-12-05): the device choice of
//! the audio device module proxy, checked against a fake platform module.
//! Not part of upstream libwebrtc.

use webrtc_sys::audio_device_controller::ffi as sys_adc;

/// Runs the proxy's device choice against a fake platform module whose
/// device list changes: a chosen speaker and microphone that are removed,
/// refused or share their name with another device never open, and the
/// voice engine's own defaults never replace them; a chosen device that
/// comes back at another index opens there; with no choice the engine's
/// default applies. Each case makes and drops its own worker thread and
/// proxy. `Err` names the first case that failed. For tests only.
pub fn check() -> Result<(), String> {
    let failure = sys_adc::adm_device_choice_check();
    if failure.is_empty() {
        Ok(())
    } else {
        Err(failure)
    }
}
