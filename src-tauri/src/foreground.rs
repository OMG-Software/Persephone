//! Windows foreground right for the core's native prompts.
//!
//! The core runs in the background, so Windows refuses its request to bring
//! a prompt to the front (the foreground lock). While the user clicks in the
//! UI window, this process owns the foreground and may grant the core the
//! right. The core is this process's parent and the only process on the
//! other end of the stdin pipe: it starts this process with `Stdio::piped`,
//! whose parent end the standard library makes as the named pipe's server.
//! The UI exits when that channel breaks, so the ID stays right for the
//! life of this process.

use std::sync::atomic::{AtomicU32, Ordering};
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::{
        Console::{GetStdHandle, STD_INPUT_HANDLE},
        Pipes::GetNamedPipeServerProcessId,
    },
    UI::WindowsAndMessaging::AllowSetForegroundWindow,
};

/// The core's process ID; 0 while unknown.
static CORE_PID: AtomicU32 = AtomicU32::new(0);

/// Records the core's process ID from the end of the core channel that is
/// still this process's standard input. Call it before the channel takes the
/// handle. A failure leaves the ID unknown, and the grant is then skipped.
pub fn record_core_pid() {
    // SAFETY: reads this process's standard handle table.
    let stdin = unsafe { GetStdHandle(STD_INPUT_HANDLE) };
    if stdin.is_null() || stdin == INVALID_HANDLE_VALUE {
        return;
    }
    let mut pid = 0_u32;
    // SAFETY: `stdin` is open and `pid` is a valid output location. The call
    // fails, without side effects, when the handle is not a named pipe.
    if unsafe { GetNamedPipeServerProcessId(stdin, &mut pid) } != 0 {
        CORE_PID.store(pid, Ordering::Release);
    }
}

/// Lets the core bring its next window to the front. Call it from the
/// handler of a click that leads to a core prompt. It grants only the core
/// (never any process) and ignores a refusal: the call fails when this
/// process is not the foreground process, and the prompt then still shows.
pub fn allow_core_foreground() {
    let pid = CORE_PID.load(Ordering::Acquire);
    if pid != 0 {
        // SAFETY: plain call with a process ID; it keeps no pointer.
        let _ = unsafe { AllowSetForegroundWindow(pid) };
    }
}
