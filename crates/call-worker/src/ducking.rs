//! Opts the worker's own speaker session out of Windows' ducking.
//!
//! While a communication stream is open, Windows lowers every other audio
//! session by the user's "communications" setting (often 80 percent). When
//! it counts the worker's microphone as such a stream and the speaker not,
//! it lowers the call's own sound. libwebrtc's streams join this process's
//! default session on an endpoint, so the opt-out
//! (`IAudioSessionControl2::SetDuckingPreference`) goes on that session,
//! before the speaker starts: it holds for streams that start after it.
//! This does not stop Windows from lowering other apps. It is best effort:
//! every failure is ignored, and no failure ends a join. Other systems have
//! no such mechanism, so this does nothing there.

use crate::mapping::is_listable_device_id;

/// The most endpoints one opt-out names: the chosen speaker and the console
/// default. The communications default comes on top of these.
const MAX_ENDPOINTS: usize = 4;

/// The longest endpoint ID taken: real IDs are about 50 characters.
const MAX_ID_CHARS: usize = 200;

/// The endpoint IDs to opt out, from the candidates in order: listed, stable
/// IDs only, each once, at most `MAX_ENDPOINTS`.
fn endpoint_set(candidates: &[Option<&str>]) -> Vec<String> {
    let mut set: Vec<String> = Vec::new();
    for id in candidates.iter().flatten() {
        let usable = !id.is_empty()
            && id.chars().count() <= MAX_ID_CHARS
            && !id.contains('\0')
            && is_listable_device_id(id);
        if usable && !set.iter().any(|known| known == id) && set.len() < MAX_ENDPOINTS {
            set.push((*id).to_owned());
        }
    }
    set
}

/// Opts the sessions of these speakers, and of the console and
/// communications defaults, out of ducking. `speaker` and `console` are
/// endpoint IDs, each may be `None`. Returns the first failing HRESULT, for
/// a content-free note; `None` when nothing failed or nothing applies.
/// It blocks briefly: call it off the async runtime threads' hot paths.
pub fn opt_out(speaker: Option<&str>, console: Option<&str>) -> Option<i32> {
    let ids = endpoint_set(&[speaker, console]);
    opt_out_endpoints(&ids, true)
}

/// Like `opt_out`, for one speaker endpoint only, before a mid-call speaker
/// switch starts it. It reads no defaults.
pub fn opt_out_speaker(speaker: &str) -> Option<i32> {
    let ids = endpoint_set(&[Some(speaker)]);
    opt_out_endpoints(&ids, false)
}

#[cfg(windows)]
fn opt_out_endpoints(ids: &[String], defaults: bool) -> Option<i32> {
    if ids.is_empty() && !defaults {
        return None;
    }
    let ids = ids.to_vec();
    // COM is set up on a thread of its own, as in `sound_defaults`.
    std::thread::Builder::new()
        .name("sound-ducking".into())
        .spawn(move || windows_ducking::run(&ids, defaults))
        .ok()
        .and_then(|thread| thread.join().ok())
        .flatten()
}

#[cfg(not(windows))]
fn opt_out_endpoints(_ids: &[String], _defaults: bool) -> Option<i32> {
    None
}

#[cfg(windows)]
mod windows_ducking {
    use windows::Win32::Media::Audio::{
        IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
        MMDeviceEnumerator, eCommunications, eConsole, eRender,
    };
    use windows::Win32::System::Com::{
        CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::core::{Interface, PCWSTR};

    /// Ends the COM use of this thread when dropped.
    struct Com;

    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: balances the successful `CoInitializeEx` in `run`, on
            // the same thread, after every COM object of it is dropped.
            unsafe { CoUninitialize() };
        }
    }

    pub fn run(ids: &[String], defaults: bool) -> Option<i32> {
        // SAFETY: a new thread with no COM state; `Com` ends it on drop.
        let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if init.is_err() {
            return Some(init.0);
        }
        let _com = Com;
        // SAFETY: COM is initialised on this thread.
        let enumerator = match unsafe {
            CoCreateInstance::<_, IMMDeviceEnumerator>(
                &MMDeviceEnumerator,
                None,
                CLSCTX_INPROC_SERVER,
            )
        } {
            Ok(enumerator) => enumerator,
            Err(error) => return Some(error.code().0),
        };
        let mut failure = None;
        let mut note = |result: windows::core::Result<()>| {
            if let Err(error) = result {
                failure.get_or_insert(error.code().0);
            }
        };
        for id in ids {
            let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: `wide` is NUL ended and outlives the call.
            let device = unsafe { enumerator.GetDevice(PCWSTR(wide.as_ptr())) };
            note(device.and_then(|device| opt_out_device(&device)));
        }
        if defaults {
            for role in [eConsole, eCommunications] {
                // SAFETY: a valid enumerator on its COM thread.
                let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, role) };
                note(device.and_then(|device| opt_out_device(&device)));
            }
        }
        failure
    }

    /// Sets the opt-out on the default session of the process on `device`.
    fn opt_out_device(device: &IMMDevice) -> windows::core::Result<()> {
        // SAFETY: `device` is valid on its COM thread; `Activate` returns
        // an owned interface or an error.
        let manager: IAudioSessionManager2 = unsafe { device.Activate(CLSCTX_ALL, None) }?;
        // SAFETY: no session GUID and cross-process flag 0 name the default
        // session of this process.
        let control = unsafe { manager.GetAudioSessionControl(None, 0) }?;
        let control: IAudioSessionControl2 = control.cast()?;
        // SAFETY: a valid session control on its COM thread.
        unsafe { control.SetDuckingPreference(true) }
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_ENDPOINTS, endpoint_set};

    const A: &str = "{0.0.0.00000000}.{aaaa}";
    const B: &str = "{0.0.0.00000000}.{bbbb}";

    /// GIVEN the same endpoint as speaker and as console default WHEN the
    /// set is built THEN it holds that endpoint once, in order.
    #[test]
    fn given_one_endpoint_twice_then_the_set_has_it_once() {
        assert_eq!(endpoint_set(&[Some(A), Some(A)]), vec![A.to_owned()]);
        assert_eq!(
            endpoint_set(&[Some(A), None, Some(B), Some(A)]),
            vec![A.to_owned(), B.to_owned()]
        );
    }

    /// GIVEN unstable `index:` IDs, empty, NUL or overlong IDs WHEN the set
    /// is built THEN none of them is in it.
    #[test]
    fn given_unusable_ids_then_the_set_refuses_them() {
        let long = "x".repeat(201);
        let set = endpoint_set(&[
            Some("index:0"),
            Some(""),
            Some("a\0b"),
            Some(&long),
            None,
            Some(A),
        ]);
        assert_eq!(set, vec![A.to_owned()]);
    }

    /// GIVEN more candidates than the bound WHEN the set is built THEN it
    /// keeps the first ones only.
    #[test]
    fn given_many_ids_then_the_set_is_bounded() {
        let ids: Vec<String> = (0..10).map(|n| format!("{{0.0.0.0}}.{{{n}}}")).collect();
        let candidates: Vec<Option<&str>> = ids.iter().map(|id| Some(id.as_str())).collect();
        let set = endpoint_set(&candidates);
        assert_eq!(set.len(), MAX_ENDPOINTS);
        assert_eq!(set[0], ids[0]);
    }

    /// GIVEN this Windows machine WHEN the opt-out runs for the defaults and
    /// for an unknown endpoint THEN it returns without a panic, whatever
    /// the machine has. The effect on Windows' mixer is not checkable here.
    #[cfg(windows)]
    #[test]
    fn given_windows_when_opting_out_then_it_returns() {
        let _ = super::opt_out(None, None);
        let _ = super::opt_out_speaker("{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}");
    }
}
