//! The session owner: the core's single authority over the protected stores
//! and the Matrix account that uses them.
//!
//! All work that touches the stores is admitted through a [`Lease`]. Locking
//! follows `docs/architecture/sdk-lifecycle.md`:
//!
//! 1. Close admission and advance the generation, so no new lease is granted
//!    and no lease from before the lock can commit a result.
//! 2. Announce the change (the core tells the UI to clear its views).
//! 3. Wait for every admitted lease to finish. A timeout leaves the session in
//!    `locking` with the stores still open and owned; locking again resumes
//!    the wait. Nothing is released early.
//! 4. Join the sync, security and sending threads, drop the SDK client,
//!    close the stores, then release the profile. A failed close leaves
//!    `lock_failed`. Unsent messages are dropped (`outbox.rs`).
//!
//! The sync loop and sign-in take one lease per unit of work and check for a
//! lock only between complete SDK operations. The SDK's own background tasks
//! are not leases: once a client has run, a completed wait does not prove they
//! stopped, so the session ends `restart_required` and will not reopen the
//! stores in this process. [`TrackedDrain::require_full_sdk_drain`] always
//! refuses until the SDK provides a stop-and-join contract.
//!
//! Encryption setup (`security.rs`) runs on its own thread, one lease per
//! step, like sync. So do changing the recovery key (ADR-0021) and
//! verifying another of the account's devices. After recovery with the
//! recovery key, the same thread downloads the key backup's room keys, one
//! room per lease, in ticks with no other work (`backup_restore.rs`). Its
//! prompts run on short-lived threads without a lease, so a prompt left open
//! never holds up a lock; an answer given after a lock (or a lock and
//! unlock) is dropped.
//!
//! Turning the profile passphrase on or off (ADR-0050) asks on a short-lived
//! thread without a lease, like the other prompts. Only the file switch that
//! follows takes `transition`, and it writes nothing unless the same session
//! is still open, so a lock during the prompt drops the answer.
//!
//! Unlocking and resetting the profile ask for the passphrase (ADR-0006) in
//! the core's own window. They run on a worker thread in the `unlocking`
//! state, which refuses every other transition, so the serving loop is never
//! blocked by an open prompt and nothing else can change the stores meanwhile.

use crate::account;
use crate::activity;
use crate::backup_restore::{self, Restore};
use crate::contacts;
use crate::credentials::{CredentialSource, NewPassword, PromptError, SecretPrompt};
use crate::homeserver::Homeserver;
use crate::identities;
use crate::media::ImageUpload;
use crate::notifications;
use crate::outbox::{Content, Outbox};
use crate::passphrase::Unlock;
use crate::presence;
use crate::recovery_file;
use crate::registration::{self, Registered};
use crate::security;
use crate::sending;
use crate::settings;
use crate::store::{self, Stores};
use crate::vault::KeyProtector;
use crate::verification::{self, Action as VerifyAction, Flow};
use matrix_sdk::{
    Client, Room,
    ruma::{
        OwnedRoomId, OwnedUserId,
        events::{
            GlobalAccountDataEvent,
            direct::DirectEventContent,
            key::verification::request::ToDeviceKeyVerificationRequestEvent,
            presence::PresenceEvent,
            room::{
                member::SyncRoomMemberEvent,
                message::{MessageType, OriginalSyncRoomMessageEvent},
            },
            typing::SyncTypingEvent,
        },
    },
};
use persephone_contracts::{
    AccountSettings, AccountState, AccountStatus, ConnectionHealth, IdentityState, PendingMessage,
    RecoveryState, SecurityError, SecurityOperation, SecurityStatus, SignInError, StoreState,
    SyncMode, UnixMillis, VerificationPhase,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, Weak,
        atomic::{AtomicBool, AtomicU16, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

/// Most leases outstanding at once.
pub const MAX_LEASES: usize = 8;
/// Longest wait between sync attempts after a failure.
const MAX_SYNC_BACKOFF: Duration = Duration::from_secs(30);
/// Shortest time between the starts of two sync rounds. A homeserver should
/// long-poll; one that answers at once must not make the core spin.
const MIN_SYNC_INTERVAL: Duration = Duration::from_millis(500);
/// Failed sync rounds in a row in which the homeserver must end the session
/// (`account::session_ended`) before the profile is deleted. The rounds are
/// a backoff apart, so one faulty moment of a server or proxy is not enough.
const ENDED_ROUNDS: u8 = 2;
/// How often the sending thread checks for queued messages.
const SEND_TICK: Duration = Duration::from_millis(100);
/// How often the security thread checks for work.
const SECURITY_TICK: Duration = Duration::from_millis(250);
/// How often the shown encryption state is read again from the store.
const SECURITY_REFRESH: Duration = Duration::from_secs(2);
/// How often the homeserver is asked again while the account seems to have no
/// identity (another device may set one up).
const IDENTITY_REQUERY: Duration = Duration::from_secs(30);
/// Stack for the security thread: the SDK's verification futures need more
/// than the default in debug builds (`docs/evidence/verified-recipients.md`).
const SECURITY_STACK_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdmissionError {
    /// The session is not open (locked, locking or never unlocked).
    Locked,
    /// [`MAX_LEASES`] leases are outstanding, or a sign-out holds new work
    /// back while it checks the key backup.
    Saturated,
}

/// Why [`Session::sign_out`] did not start. Nothing changed in either case.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignOutRefused {
    /// Every lease stayed in use until the timeout.
    Saturated,
    /// This device's room keys are not all in a key backup, and the caller
    /// did not choose to lose them.
    KeysNotBackedUp,
}

/// Proof that leased work drained before the stores closed. It says nothing
/// about work outside the owner.
#[derive(Debug)]
pub struct TrackedDrain {
    _private: (),
}

#[derive(Debug, PartialEq, Eq)]
pub struct IncompleteSdkDrain;

impl TrackedDrain {
    /// Refuses to treat leased work as a full SDK drain.
    pub fn require_full_sdk_drain(&self) -> Result<(), IncompleteSdkDrain> {
        Err(IncompleteSdkDrain)
    }
}

/// Receives the session's changes. Called outside the session's own locks.
pub trait SessionListener: Send + Sync {
    /// A sync round touched these rooms.
    fn rooms_changed(&self, rooms: &[String]);
    /// The account's status changed.
    fn session_changed(&self);
    /// The account's status changed within the same session, such as a
    /// presence refusal: what the page shows stays, and it reads the status
    /// again.
    fn account_changed(&self) {}
    /// The account's encryption state changed.
    fn security_changed(&self) {}
    /// A message the user sent in this room changed state.
    fn outbox_changed(&self, _room_id: &str) {}
    /// Room keys arrived for these rooms, so messages there that could not
    /// be decrypted may be readable now.
    fn room_keys_arrived(&self, _rooms: &account::KeyRooms) {}
    /// The account's direct-message rooms changed (`m.direct`), so the room
    /// list names different contacts. Account data touches no room, so a
    /// sync round that brings only this reports no rooms.
    fn direct_rooms_changed(&self) {}
    /// A message to alert of arrived (ADR-0022, ADR-0073): the room's and
    /// sender's projected names, never its text. Called only while desktop
    /// notifications or the taskbar flash are on; both names are empty
    /// unless `alert.names`.
    fn notify(&self, _room: &str, _sender: &str, _alert: crate::notifications::Alert) {}
    /// The rings and call flags the call handlers keep (ADR-0052).
    fn rings(&self) -> Option<&crate::calls::rings::Rings> {
        None
    }
    fn call_rooms(&self) -> Option<&crate::calls::rings::CallRooms> {
        None
    }
    /// A ring was accepted, ended or replaced.
    fn rings_changed(&self) {}
    /// A room's call flag changed.
    fn room_call_changed(&self, _room: &str) {}
    /// An incoming call ring arrived and desktop notifications or the
    /// taskbar flash are on. Both names are empty unless `alert.names`. It
    /// makes the "Incoming call" desktop notification (ADR-0052) and the
    /// flash (ADR-0073).
    fn notify_call(&self, _room: &str, _sender: &str, _alert: crate::notifications::Alert) {}
    /// The signed-in account ended or changed: a sign-out, a failed sign-in
    /// or another user. Not called when a sync error or its recovery keeps
    /// the same account. The call handlers' rings and flags end.
    fn account_ended(&self) {}
    /// Called after each sync round with the rooms this account has joined,
    /// so rings and flags of a left room end.
    fn check_rooms(&self, _joined: &dyn Fn(&matrix_sdk::ruma::RoomId) -> bool) {}
    /// The homeserver ended the session; [`Session::finish_ended`] deletes
    /// the profile. Called on the sync thread, which then stops.
    fn session_ended(&self) {}
}

/// Why a message was not queued.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendRefusal {
    /// No signed-in account, or the session is not open.
    Unavailable,
    /// Too many messages are waiting.
    Full,
}

struct Inner {
    state: StoreState,
    stores: Option<Arc<Stores>>,
    generation: u64,
    active: usize,
    /// A sign-out is checking the key backup: new work other than a running
    /// call's ([`Shared::admit_while`]) is refused as saturated until it
    /// gives up or the lock closes admission.
    held: bool,
}

struct ActiveAccount {
    client: Client,
    sync: Option<JoinHandle<()>>,
    security: Option<JoinHandle<()>>,
    sender: Option<JoinHandle<()>>,
    user_id: String,
    /// The homeserver as the prompts name it.
    host: String,
}

/// Work for the security thread, with the secret the user entered.
enum SecurityCommand {
    SetUp {
        password: Zeroizing<String>,
        source: Arc<dyn CredentialSource>,
    },
    Recover(Zeroizing<String>),
    /// Set up recovery alone, for an identity this device already holds.
    SetUpRecovery {
        source: Arc<dyn CredentialSource>,
    },
    /// Start, accept, confirm or cancel a verification with another device.
    Verify(VerifyAction),
    /// Accept a room member's new identity; the user said yes in the core's
    /// own window (ADR-0007).
    AcceptIdentity {
        room_id: String,
        user_id: OwnedUserId,
        was_verified: bool,
    },
    /// Replace the recovery key; the user said yes in the core's own window
    /// (ADR-0021).
    ResetRecoveryKey {
        source: Arc<dyn CredentialSource>,
    },
    /// Delete the homeserver's key backup this device cannot use and start a
    /// new one; the user said yes in the core's own window (ADR-0040).
    StartNewBackup {
        source: Arc<dyn CredentialSource>,
    },
}

struct SecurityShared {
    status: SecurityStatus,
    command: Option<SecurityCommand>,
    /// This device holds the private cross-signing keys of a published
    /// identity, so recovery can be set up from it.
    can_set_up_recovery: bool,
}

impl Default for SecurityShared {
    fn default() -> Self {
        Self {
            status: SecurityStatus::unknown(),
            command: None,
            can_set_up_recovery: false,
        }
    }
}

/// Observations from this session's sync loop. This does not prove reachability.
struct SyncHealth {
    mode: SyncMode,
    last_attempt_at: Option<u64>,
    last_success_at: Option<u64>,
    consecutive_failures: u32,
    retry_delay_ms: u32,
    last_error: Option<SignInError>,
}

impl Default for SyncHealth {
    /// Start without sync observations or a selected sync mode.
    fn default() -> Self {
        Self {
            mode: SyncMode::Unknown,
            last_attempt_at: None,
            last_success_at: None,
            consecutive_failures: 0,
            retry_delay_ms: 0,
            last_error: None,
        }
    }
}

impl SyncHealth {
    /// Record one sync outcome; saturate failure counts and bound the reported retry delay.
    fn observe(
        &mut self,
        attempt: Option<u64>,
        mode: SyncMode,
        error: Option<SignInError>,
        retry: Duration,
    ) {
        self.mode = mode;
        if attempt.is_some() {
            self.last_attempt_at = attempt;
        }
        self.last_error = error;
        if error.is_some() {
            self.consecutive_failures = self.consecutive_failures.saturating_add(1);
            self.retry_delay_ms = retry.as_millis().min(u128::from(u32::MAX)) as u32;
        } else {
            self.last_success_at = observed_time();
            self.consecutive_failures = 0;
            self.retry_delay_ms = 0;
        }
    }
}

/// Return representable Unix milliseconds, or none if the system clock is unusable.
fn observed_time() -> Option<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok())
        .filter(|value| *value < (1u64 << 53))
}

struct Shared {
    inner: Mutex<Inner>,
    /// Notified when a lease ends or a lock begins.
    drained: Condvar,
    status: Mutex<AccountStatus>,
    health: Mutex<SyncHealth>,
    account: Mutex<Option<ActiveAccount>>,
    listener: Mutex<Option<Arc<dyn SessionListener>>>,
    /// Set once any SDK client was built over these stores.
    client_ran: AtomicBool,
    /// Set by the sync loop when the homeserver ended the session; cleared
    /// once [`Session::finish_ended`] has locked the stores.
    ended: AtomicBool,
    /// The account's desktop-notification setting, kept here so the sync's
    /// notification handler need not read the store (ADR-0022).
    toasts: AtomicBool,
    /// Whether those notifications name the sender and room.
    toast_names: AtomicBool,
    /// The account's taskbar flash setting (ADR-0073), kept here likewise.
    flash: AtomicBool,
    /// The account's settings for a call that starts in a room: the desktop
    /// notification and the ring, each its own switch (on by default).
    room_call_toast: AtomicBool,
    room_call_ring: AtomicBool,
    /// The account's settings for typing notices and public read receipts,
    /// kept here so sending them need not read the store (ADR-0023).
    send_typing: AtomicBool,
    send_receipts: AtomicBool,
    /// The account's idle lock, in minutes (0: off; ADR-0025).
    idle_lock_minutes: AtomicU16,
    /// Who is typing in each room, from the sync.
    typing: Arc<activity::Typing>,
    /// When this account's presence may change next (ADR-0057).
    presence: Mutex<presence::Writer>,
    /// The presence of the direct-message contacts.
    contacts_presence: Arc<presence::Book>,
    /// The presence of the members the member panel last listed.
    members_presence: Arc<presence::Members>,
    security: Mutex<SecurityShared>,
    outbox: Mutex<Outbox>,
}

impl crate::calls::ring_events::Env for Shared {
    fn listener(&self) -> Option<Arc<dyn SessionListener>> {
        Shared::listener(self)
    }

    fn alert(&self) -> Option<notifications::Alert> {
        self.alert()
    }

    fn room_call_settings(&self) -> notifications::RoomCallSettings {
        notifications::RoomCallSettings {
            ring: self.room_call_ring.load(Ordering::SeqCst),
            toast: self.room_call_toast.load(Ordering::SeqCst),
            names: self.toast_names.load(Ordering::SeqCst),
            flash: self.flash.load(Ordering::SeqCst),
        }
    }

    fn open_generation(&self) -> Option<u64> {
        Shared::open_generation(self)
    }

    fn while_open(&self, generation: u64, action: &mut dyn FnMut()) {
        // `close_admission` advances the generation under this lock and
        // clears the UI's notifications after it, so whatever `action`
        // queues here is either cleared by that lock or never queued.
        let inner = lock(self);
        if inner.generation == generation && inner.state == StoreState::Protected {
            action();
        }
    }
}

fn guard<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn lock(shared: &Shared) -> MutexGuard<'_, Inner> {
    guard(&shared.inner)
}

impl Shared {
    fn admit(self: &Arc<Self>) -> Result<Lease, AdmissionError> {
        self.admit_while(false)
    }

    /// `through_hold` admits work while a sign-out holds new work back. Only
    /// a running call's operations pass: refusing them would end the call
    /// although the sign-out may still be refused. They add no room key a
    /// history needs: membership state, delayed events and Olm to-device
    /// call keys are not Megolm, and the one encrypted event, the ring when a
    /// call starts, only keeps this device from reading its own ring.
    fn admit_while(self: &Arc<Self>, through_hold: bool) -> Result<Lease, AdmissionError> {
        let mut inner = lock(self);
        let Some(stores) = inner
            .stores
            .clone()
            .filter(|_| inner.state == StoreState::Protected)
        else {
            return Err(AdmissionError::Locked);
        };
        if inner.active >= MAX_LEASES || (inner.held && !through_hold) {
            return Err(AdmissionError::Saturated);
        }
        inner.active += 1;
        Ok(Lease {
            shared: self.clone(),
            generation: inner.generation,
            stores: Some(stores),
        })
    }

    fn with_client(self: &Arc<Self>) -> Result<Option<(Lease, Client)>, AdmissionError> {
        self.with_client_while(false)
    }

    fn with_client_while(
        self: &Arc<Self>,
        through_hold: bool,
    ) -> Result<Option<(Lease, Client)>, AdmissionError> {
        let lease = self.admit_while(through_hold)?;
        let client = guard(&self.account)
            .as_ref()
            .map(|account| account.client.clone());
        Ok(client.map(|client| (lease, client)))
    }

    fn listener(&self) -> Option<Arc<dyn SessionListener>> {
        guard(&self.listener).clone()
    }

    /// What the UI does for a notification now, from the account's settings
    /// (ADR-0022, ADR-0073), or `None` for nothing.
    fn alert(&self) -> Option<notifications::Alert> {
        notifications::Alert::of(
            self.toasts.load(Ordering::SeqCst),
            self.toast_names.load(Ordering::SeqCst),
            self.flash.load(Ordering::SeqCst),
        )
    }

    /// The homeserver refused this account's presence choice, or a new
    /// choice ended that refusal: the page reads `app_status` again. Called
    /// with no lock held.
    fn presence_refusal_changed(&self) {
        if let Some(listener) = self.listener() {
            listener.account_changed();
        }
    }

    /// The generation of the open session, or `None` while it is not open.
    fn open_generation(&self) -> Option<u64> {
        let inner = lock(self);
        (inner.state == StoreState::Protected).then_some(inner.generation)
    }

    /// Changes the encryption state only while the session is still the open
    /// one of `generation`. The check and the change happen under the lock a
    /// lock takes to advance the generation, so nothing written here outlives
    /// a lock (which then resets the state). Tells the listener, after both
    /// locks are released, if the status changed. `None` when the session
    /// moved on.
    fn with_security<R>(
        &self,
        generation: u64,
        change: impl FnOnce(&mut SecurityShared) -> R,
    ) -> Option<R> {
        let (result, changed) = {
            let inner = lock(self);
            if inner.generation != generation || inner.state != StoreState::Protected {
                return None;
            }
            let mut security = guard(&self.security);
            let before = security.status.clone();
            let result = change(&mut security);
            (result, security.status != before)
        };
        if changed && let Some(listener) = self.listener() {
            listener.security_changed();
        }
        Some(result)
    }

    fn set_status(&self, status: AccountStatus) {
        let same_account = {
            let mut current = guard(&self.status);
            let same = same_signed_in_account(&current, &status);
            *current = status;
            same
        };
        if let Some(listener) = self.listener() {
            if !same_account {
                listener.account_ended();
            }
            listener.session_changed();
        }
    }

    /// Waits up to `period`; returns `false` early once the session is no
    /// longer open.
    fn wait_open(&self, period: Duration) -> bool {
        let inner = lock(self);
        let (inner, _) = self
            .drained
            .wait_timeout_while(inner, period, |inner| inner.state == StoreState::Protected)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inner.state == StoreState::Protected
    }
}

pub struct Session {
    profile: Option<PathBuf>,
    /// False only for [`Session::not_configured`], the synthetic views.
    configured: bool,
    protector: Arc<dyn KeyProtector>,
    unlock: Unlock,
    shared: Arc<Shared>,
    /// Serializes lock, unlock and the passphrase switch; admission does not
    /// take it. Shared with the switch's worker thread.
    transition: Arc<Mutex<()>>,
}

/// Takes a lease and the client for one complete operation, or `None` once
/// the session stops admitting work (lock, sign-out, saturation, no account).
pub type Admission = Arc<dyn Fn() -> Option<(Lease, Client)> + Send + Sync>;

/// Admitted work. While a lease exists the stores stay open; its results are
/// published only through [`Lease::commit`], which refuses once the session
/// has begun to lock.
pub struct Lease {
    shared: Arc<Shared>,
    generation: u64,
    /// `Some` for the lease's whole life; taken only in `drop`.
    stores: Option<Arc<Stores>>,
}

impl Lease {
    pub fn stores(&self) -> &Stores {
        self.stores.as_ref().expect("held until the lease drops")
    }

    /// The session generation this lease was granted in. Results kept beyond
    /// the lease (such as image handles) are bound to it.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Runs a short update only if the session has not begun to lock since
    /// this lease was granted. The update runs under the session's lock, so a
    /// lock cannot begin halfway through it; it must not block.
    pub fn commit<T>(&self, update: impl FnOnce() -> T) -> Result<T, AdmissionError> {
        let inner = lock(&self.shared);
        if inner.state != StoreState::Protected || inner.generation != self.generation {
            return Err(AdmissionError::Locked);
        }
        Ok(update())
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        // Release the stores before counting this lease out: a locker woken
        // by the count must find the session holding the only reference.
        // (Fields drop only after this body, so it cannot be left to them.)
        drop(self.stores.take());
        let mut inner = lock(&self.shared);
        inner.active = inner.active.saturating_sub(1);
        self.shared.drained.notify_all();
    }
}

fn failed(error: SignInError) -> AccountStatus {
    AccountStatus {
        presence_refused: false,
        state: AccountState::SignInFailed,
        user_id: None,
        error: Some(error),
    }
}

/// Whether both statuses are signed in to the same account, as before and
/// after a sync error or its recovery.
fn same_signed_in_account(before: &AccountStatus, after: &AccountStatus) -> bool {
    before.state == AccountState::SignedIn
        && after.state == AccountState::SignedIn
        && before.user_id.is_some()
        && before.user_id == after.user_id
}

fn signed_in(user_id: &str, error: Option<SignInError>) -> AccountStatus {
    AccountStatus {
        presence_refused: false,
        state: AccountState::SignedIn,
        // Matrix user IDs are at most 255 bytes; anything else is not shown.
        user_id: (user_id.len() <= 255 && !user_id.chars().any(char::is_control))
            .then(|| user_id.to_owned()),
        error,
    }
}

fn prompt_error(error: PromptError) -> SignInError {
    match error {
        PromptError::Cancelled => SignInError::Cancelled,
        PromptError::Unsupported => SignInError::Unsupported,
        PromptError::Invalid | PromptError::Failed => SignInError::Failed,
    }
}

/// Asks for a new account password twice, until both entries match.
fn new_password(
    source: &dyn CredentialSource,
    username: &str,
    host: &str,
) -> Result<Zeroizing<String>, SignInError> {
    let ask = |step| {
        source
            .ask_secret(SecretPrompt::NewAccountPassword {
                username,
                host,
                step,
            })
            .map_err(prompt_error)
    };
    let mut step = NewPassword::Choose;
    loop {
        let first = ask(step)?;
        let second = ask(NewPassword::Confirm)?;
        if first == second {
            return Ok(first);
        }
        step = NewPassword::Mismatch;
    }
}

/// One registration request's result, inside the stores' runtime.
enum Step {
    Done(Client, String),
    Token(Option<String>),
}

/// The steps of [`Session::register`] on its worker thread. `Err(None)`
/// means a lock abandoned the attempt. A client that does not become the
/// account is dropped inside the stores' runtime.
fn register_account(
    shared: &Arc<Shared>,
    started: u64,
    homeserver: &Homeserver,
    username: &str,
    source: &dyn CredentialSource,
) -> Result<(Lease, Client, String), Option<SignInError>> {
    let admit = || match shared.admit() {
        Ok(lease) if lease.generation == started => Ok(lease),
        _ => Err(None),
    };
    let host = homeserver.display_host();
    // The name first, so a taken one is reported before any prompt.
    let lease = admit()?;
    shared.client_ran.store(true, Ordering::SeqCst);
    lease.stores().block_on(async {
        let client = account::build_client(homeserver, lease.stores()).await?;
        let checked = registration::check_username(&client, username).await;
        drop(client);
        checked
    })?;
    lease.commit(|| ()).map_err(|_| None)?;
    drop(lease);
    let password = new_password(source, username, &host)?;
    let mut token: Option<(Zeroizing<String>, Option<String>)> = None;
    loop {
        let lease = admit()?;
        let result = lease.stores().block_on(async {
            let client = account::build_client(homeserver, lease.stores()).await?;
            let sent = token
                .as_ref()
                .map(|(token, session)| (token.as_str(), session.clone()));
            match registration::register(
                &client,
                homeserver,
                lease.stores(),
                username,
                &password,
                sent,
            )
            .await
            {
                Ok(Registered::Done(user_id)) => Ok(Step::Done(client, user_id)),
                Ok(Registered::NeedsToken(session)) => {
                    drop(client);
                    Ok(Step::Token(session))
                }
                Err(error) => {
                    drop(client);
                    Err(error)
                }
            }
        });
        match result {
            Ok(Step::Done(client, user_id)) => return Ok((lease, client, user_id)),
            // Asked again after a token was sent: it was not accepted.
            Ok(Step::Token(_)) if token.is_some() => return Err(Some(SignInError::TokenRejected)),
            Ok(Step::Token(session)) => {
                lease.commit(|| ()).map_err(|_| None)?;
                drop(lease);
                let value = source
                    .ask_secret(SecretPrompt::RegistrationToken { host: &host })
                    .map_err(|error| Some(prompt_error(error)))?;
                token = Some((value, session));
            }
            Err(error) => return Err(Some(error)),
        }
    }
}

/// Starts the account: records it, then runs its sync loop on a thread.
/// Refused (and the client dropped) if a lock began since `lease`.
fn install(shared: &Arc<Shared>, lease: Lease, client: Client, user_id: String) {
    let host = Homeserver::parse(client.homeserver().as_str())
        .map(|homeserver| homeserver.display_host())
        .unwrap_or_default();
    let loaded = lease
        .stores()
        .block_on(settings::load(lease.stores()))
        .unwrap_or_default();
    shared
        .toasts
        .store(loaded.desktop_notifications, Ordering::SeqCst);
    shared
        .toast_names
        .store(loaded.notification_names, Ordering::SeqCst);
    shared.flash.store(loaded.flash_taskbar, Ordering::SeqCst);
    shared
        .room_call_toast
        .store(loaded.room_call_toast, Ordering::SeqCst);
    shared
        .room_call_ring
        .store(loaded.room_call_ring, Ordering::SeqCst);
    shared
        .send_typing
        .store(loaded.send_typing, Ordering::SeqCst);
    shared
        .send_receipts
        .store(loaded.send_read_receipts, Ordering::SeqCst);
    shared
        .idle_lock_minutes
        .store(loaded.idle_lock_minutes, Ordering::SeqCst);
    *guard(&shared.presence) = presence::Writer::new(loaded.share_presence, loaded.presence);
    let installed = lease.commit(|| {
        *guard(&shared.health) = SyncHealth::default();
        *guard(&shared.account) = Some(ActiveAccount {
            client: client.clone(),
            sync: None,
            security: None,
            sender: None,
            user_id: user_id.clone(),
            host,
        });
    });
    if installed.is_err() {
        // A lock began first: the account never starts.
        {
            let _context = lease.stores().runtime().enter();
            drop(client);
        }
        drop(lease);
        shared.set_status(AccountStatus::signed_out());
        return;
    }
    let runtime = lease.stores().runtime().handle().clone();
    drop(lease);
    {
        // Spawn under the account entry, so a lock that takes the entry also
        // gets the handle to join. If a lock already took it, do not start.
        let mut account = guard(&shared.account);
        let Some(entry) = account.as_mut() else {
            let _context = runtime.enter();
            drop(client);
            return;
        };
        if let Ok(owned_user) = OwnedUserId::try_from(user_id.as_str()) {
            let security_shared = shared.clone();
            let security_client = client.clone();
            let security_runtime = runtime.clone();
            entry.security = std::thread::Builder::new()
                .name("core-security".into())
                .stack_size(SECURITY_STACK_BYTES)
                .spawn(move || {
                    run_security(
                        &security_shared,
                        security_client,
                        owned_user,
                        security_runtime,
                    )
                })
                .ok();
        }
        let sender_shared = shared.clone();
        let sender_client = client.clone();
        let sender_runtime = runtime.clone();
        entry.sender = std::thread::Builder::new()
            .name("core-send".into())
            .stack_size(SECURITY_STACK_BYTES)
            .spawn(move || run_sender(&sender_shared, sender_client, sender_runtime))
            .ok();
        let thread_shared = shared.clone();
        let thread_user = user_id.clone();
        let thread_runtime = runtime.clone();
        entry.sync = std::thread::Builder::new()
            .name("core-sync".into())
            // Sync processes verification messages, whose SDK futures need
            // more than the default stack in debug builds.
            .stack_size(SECURITY_STACK_BYTES)
            .spawn(move || run_sync(&thread_shared, client, thread_user, thread_runtime))
            .ok();
    }
    shared.set_status(signed_in(&user_id, None));
}

/// The sync loop: one lease per complete round; a lock is noticed between
/// rounds. Drops its SDK values inside the stores' runtime.
fn run_sync(
    shared: &Arc<Shared>,
    client: Client,
    user_id: String,
    runtime: tokio::runtime::Handle,
) {
    let mut backoff = Duration::from_secs(1);
    let mut engine = None;
    // The SDK's room-key stream, taken once per round; a receiver, not a task.
    let mut keys = None;
    // The SDK's stream of changed user identities, taken once per round; a
    // receiver, not a task. Any update may change a room's paused state.
    let mut identities = None;
    // Set by the SDK while it processes a round that changed `m.direct`.
    let direct = Arc::new(AtomicBool::new(false));
    let noted = direct.clone();
    let direct_handler = {
        let _context = runtime.enter();
        client.add_event_handler(move |_: GlobalAccountDataEvent<DirectEventContent>| {
            noted.store(true, Ordering::SeqCst);
            std::future::ready(())
        })
    };
    // Typing notices are ephemeral: kept as they arrive, for the page to ask.
    let typing = shared.typing.clone();
    let typing_handler = {
        let _context = runtime.enter();
        client.add_event_handler(move |event: SyncTypingEvent, room: matrix_sdk::Room| {
            typing.set(
                room.room_id().as_str(),
                event.content.user_ids.iter().map(|user| &**user),
            );
            std::future::ready(())
        })
    };
    // Contacts' and listed members' presence from classic sync (ADR-0057);
    // Sliding Sync has none. Contacts whose shown presence changed, at most
    // one entry each, and whether a listed member's did.
    let presence_changed: Arc<Mutex<Vec<OwnedUserId>>> = Arc::default();
    let members_changed: Arc<AtomicBool> = Arc::default();
    let presence_handler = {
        let _context = runtime.enter();
        let book = shared.contacts_presence.clone();
        let members = shared.members_presence.clone();
        let changed = presence_changed.clone();
        let members_noted = members_changed.clone();
        client.add_event_handler(move |event: PresenceEvent| {
            let status = presence::status(&event.content.presence);
            if members.book().note(&event.sender, status, Instant::now()) {
                members_noted.store(true, Ordering::Relaxed);
            }
            if book.note(&event.sender, status, Instant::now()) {
                let mut changed = guard(&changed);
                if !changed.contains(&event.sender) && changed.len() < presence::MAX_CONTACTS {
                    changed.push(event.sender);
                }
            }
            std::future::ready(())
        })
    };
    // Incoming call rings and call flags (ADR-0052).
    let ring_handlers = {
        let _context = runtime.enter();
        let env: Arc<dyn crate::calls::ring_events::Env> = shared.clone();
        crate::calls::ring_events::register(&client, Arc::downgrade(&env))
    };
    // Sliding Sync asks only for this account's own member event, and the
    // SDK reads room state from `required_state` alone, never from the
    // timeline. So once the member list is loaded, another person's join,
    // leave or new name never reaches the store: an invited person who
    // joined stays invited. Any member event seen in a round marks the list
    // as missing, and the next member listing asks the homeserver again.
    let members_handler = {
        let _context = runtime.enter();
        client.add_event_handler(|_: SyncRoomMemberEvent, room: Room| {
            room.mark_members_missing();
            std::future::ready(())
        })
    };
    // Every event's metadata for the diagnostic log; nothing while it is off
    // (ADR-0058).
    let diagnostic_handlers = {
        let _context = runtime.enter();
        crate::diagnostics::events::register(&client)
    };
    // The SDK keeps notification handlers as long as the client, so this one
    // holds the session only weakly.
    let mut notifying = false;
    let notified: Weak<Shared> = Arc::downgrade(shared);
    // The access token last saved, so a refreshed OAuth token is saved once
    // (ADR-0030); `None` until the first round saves or confirms it.
    let mut saved_token: Option<Zeroizing<String>> = None;
    // How the SDK reports a refused or refreshed token; a receiver, not a
    // task. Read after a failed round only.
    let mut changes = client.subscribe_to_session_changes();
    // Rounds in a row that ended the session; anything else starts again.
    let mut ended_rounds = 0u8;
    loop {
        let lease = match shared.admit() {
            Ok(lease) => lease,
            Err(AdmissionError::Locked) => break,
            Err(AdmissionError::Saturated) => {
                if !shared.wait_open(Duration::from_millis(100)) {
                    break;
                }
                continue;
            }
        };
        let started = Instant::now();
        let mut attempted_at = None;
        let _ = lease.commit(|| guard(&shared.health).retry_delay_ms = 0);
        let outcome = lease.stores().block_on(async {
            if !notifying {
                notifying = true;
                let notified = notified.clone();
                client
                    .register_notification_handler(move |notification, room, client| {
                        let notified = notified.clone();
                        async move {
                            let Some(shared) = notified.upgrade() else {
                                return;
                            };
                            if shared.alert().is_none() {
                                return;
                            }
                            if let Some((room, sender)) =
                                notifications::shown(&notification, &room, &client).await
                                && let Some(listener) = shared.listener()
                                // Read again: the lookup awaited, and the
                                // settings may have changed meanwhile.
                                && let Some(alert) = shared.alert()
                            {
                                // Without names, none leaves the core.
                                if alert.names {
                                    listener.notify(&room, &sender, alert);
                                } else {
                                    listener.notify("", "", alert);
                                }
                            }
                        }
                    })
                    .await;
            }
            if keys.is_none() {
                keys = client
                    .encryption()
                    .room_keys_received_stream()
                    .await
                    .map(Box::pin);
            }
            if engine.is_none() {
                engine = Some(account::select_engine(&client).await?);
            }
            if identities.is_none() {
                identities = client
                    .encryption()
                    .user_identities_stream()
                    .await
                    .ok()
                    .map(Box::pin);
            }
            attempted_at = observed_time();
            let carried = presence_before_round(shared, &client).await;
            let engine = engine.as_ref().expect("selected above");
            let rooms = account::sync_round(&client, engine, carried).await;
            // Saved even when the round failed: the SDK may have refreshed the
            // token, spending the old refresh token, before the error.
            saved_token =
                account::save_if_refreshed(&client, lease.stores(), saved_token.take()).await;
            let mut rooms = rooms?;
            let looks_up = matches!(engine, account::Engine::Sliding(_));
            let changed = std::mem::take(&mut *guard(&presence_changed));
            let noted = members_changed.swap(false, Ordering::Relaxed);
            // Both at once, so their lookups add one timeout to the round.
            let (contact_rooms, members_room) = tokio::join!(
                contacts_presence(shared, &client, looks_up, changed),
                members_presence(shared, &client, looks_up, noted),
            );
            for room in contact_rooms.into_iter().chain(members_room) {
                if !rooms.contains(&room) {
                    rooms.push(room);
                }
            }
            let keyed = match keys.as_mut() {
                Some(stream) => Some(account::take_key_rooms(stream.as_mut()).await),
                None => None,
            };
            let changed = match identities.as_mut() {
                Some(stream) => account::take_any(stream.as_mut()).await,
                None => false,
            };
            Ok::<_, SignInError>((rooms, keyed, changed))
        });
        let refused = outcome.is_err()
            && lease
                .stores()
                .block_on(account::session_ended(&client, &mut changes));
        ended_rounds = if refused {
            ended_rounds.saturating_add(1)
        } else {
            0
        };
        let ended = ended_rounds >= ENDED_ROUNDS;
        // Recorded only while this session is still the open one: after a
        // lock, the next start finds the refused token again.
        let committed = lease
            .commit(|| {
                let mode = match engine.as_ref() {
                    Some(account::Engine::Sliding(_)) => SyncMode::Sliding,
                    Some(account::Engine::Classic) => SyncMode::Classic,
                    None => SyncMode::Unknown,
                };
                guard(&shared.health).observe(
                    attempted_at,
                    mode,
                    outcome.as_ref().err().copied(),
                    if ended { Duration::ZERO } else { backoff },
                );
                if ended {
                    shared.ended.store(true, Ordering::SeqCst);
                }
            })
            .is_ok();
        drop(lease);
        if !committed {
            break;
        }
        if ended {
            // Nothing more to sync; the session deletes the profile.
            if let Some(listener) = shared.listener() {
                listener.session_ended();
            }
            break;
        }
        match outcome {
            Ok((rooms, keyed, identities_changed)) => {
                backoff = Duration::from_secs(1);
                if guard(&shared.status).error.is_some() {
                    shared.set_status(signed_in(&user_id, None));
                }
                if let Some(listener) = shared.listener() {
                    if !rooms.is_empty() {
                        listener.rooms_changed(&rooms);
                    }
                    if direct.swap(false, Ordering::SeqCst) {
                        listener.direct_rooms_changed();
                    }
                    if identities_changed {
                        listener.security_changed();
                    }
                    listener.check_rooms(&|room| {
                        client
                            .get_room(room)
                            .is_some_and(|room| room.state() == matrix_sdk::RoomState::Joined)
                    });
                    if let Some(keyed) = keyed.filter(|keyed| !keyed.is_empty()) {
                        listener.room_keys_arrived(&keyed);
                    }
                }
                let elapsed = started.elapsed();
                if elapsed < MIN_SYNC_INTERVAL && !shared.wait_open(MIN_SYNC_INTERVAL - elapsed) {
                    break;
                }
            }
            Err(error) => {
                // A discovery or sync failure is reported and retried; it
                // never switches the sync mode.
                if guard(&shared.status).error != Some(error) {
                    shared.set_status(signed_in(&user_id, Some(error)));
                }
                if !shared.wait_open(backoff) {
                    break;
                }
                backoff = (backoff * 2).min(MAX_SYNC_BACKOFF);
            }
        }
    }
    let _context = runtime.enter();
    client.remove_event_handler(direct_handler);
    client.remove_event_handler(typing_handler);
    client.remove_event_handler(presence_handler);
    for handler in ring_handlers {
        client.remove_event_handler(handler);
    }
    client.remove_event_handler(members_handler);
    for handler in diagnostic_handlers {
        client.remove_event_handler(handler);
    }
    drop(changes);
    drop(identities);
    drop(keys);
    drop(engine);
    drop(client);
}

/// Sends a waiting presence change, then gives the `set_presence` value of
/// the next sync request (ADR-0057). A failed or timed-out `PUT` is sent
/// again after a growing wait; it changes nothing twice, so a repeat is
/// harmless. A refused one is not sent again until the setting changes.
async fn presence_before_round(
    shared: &Shared,
    client: &Client,
) -> matrix_sdk::ruma::presence::PresenceState {
    let put = guard(&shared.presence).take_put(Instant::now());
    if let Some(state) = put {
        let sent = tokio::time::timeout(
            presence::PUT_TIMEOUT,
            client.set_presence(state.clone(), None, true),
        )
        .await;
        let end = match sent {
            Ok(Ok(())) => presence::PutEnd::Sent,
            Ok(Err(error)) => match error.as_client_api_error() {
                Some(answer) => presence::answered(
                    answer.status_code.as_u16(),
                    presence::rate_limit_wait(error.client_api_error_kind(), SystemTime::now()),
                ),
                // No answer that can be read: it may have been applied.
                None => presence::PutEnd::Unknown,
            },
            // Timed out: the request may still reach the homeserver.
            Err(_) => presence::PutEnd::Unknown,
        };
        let refused = {
            let mut writer = guard(&shared.presence);
            let before = writer.refused();
            writer.put_ended(state, end, Instant::now());
            !before && writer.refused()
        };
        if refused {
            shared.presence_refusal_changed();
        }
    }
    guard(&shared.presence).for_sync(Instant::now())
}

/// Tracks the direct-message contacts' presence after a round. For the due
/// ones, Sliding Sync (`looks_up`) asks the homeserver, and classic sync
/// reads the SDK's store. Returns the rooms whose contact's presence
/// changed, including the contacts in `changed` from classic sync's events.
/// A failed lookup keeps the presence as it was.
async fn contacts_presence(
    shared: &Shared,
    client: &Client,
    looks_up: bool,
    mut changed: Vec<OwnedUserId>,
) -> Vec<String> {
    let mut rooms = client.joined_rooms();
    rooms.sort_by(|a, b| a.room_id().cmp(b.room_id()));
    let contacts: Vec<(OwnedRoomId, OwnedUserId)> = rooms
        .iter()
        .filter_map(|room| {
            contacts::contact_of(client, room).map(|user| (room.room_id().to_owned(), user))
        })
        .take(presence::MAX_CONTACTS)
        .collect();
    let book = &shared.contacts_presence;
    book.track(contacts.iter().map(|(_, user)| &**user));
    let due = book.due(Instant::now());
    // Both at once, so a round waits for one timeout at most: the round
    // must not delay the next carried presence past the homeserver's
    // timeout (`presence::SYNC_CARRY_GAP`).
    let (first, second) = tokio::join!(
        presence_of(client, due.first(), looks_up),
        presence_of(client, due.get(1), looks_up),
    );
    for (user, status) in due.into_iter().zip([first, second]) {
        if let Some(status) = status
            && book.note(&user, status, Instant::now())
        {
            changed.push(user);
        }
    }
    contacts
        .into_iter()
        .filter(|(_, user)| changed.contains(user))
        .map(|(room, _)| room.to_string())
        .collect()
}

// `contacts_presence` asks for exactly two contacts at once.
const _: () = assert!(presence::LOOKUPS_PER_ROUND == 2);

/// Looks up the due presence of the members the member panel last listed,
/// all at once, like [`contacts_presence`], while that listing is recent
/// (`presence::MEMBER_LISTING_AGE`). Returns the room listed now when a
/// shown presence changed, here or (`noted`) from classic sync's events, so
/// the page lists its members again. The page may have listed another room
/// during the lookups: the book is shared, so that room's listing shows a
/// member of both rooms with the new presence. A failed lookup keeps the
/// presence as it was.
async fn members_presence(
    shared: &Shared,
    client: &Client,
    looks_up: bool,
    noted: bool,
) -> Option<String> {
    let members = &shared.members_presence;
    members.listed(Instant::now())?;
    let book = members.book();
    let due = book.due(Instant::now());
    let (first, second, third, fourth) = tokio::join!(
        presence_of(client, due.first(), looks_up),
        presence_of(client, due.get(1), looks_up),
        presence_of(client, due.get(2), looks_up),
        presence_of(client, due.get(3), looks_up),
    );
    let mut changed = noted;
    for (user, status) in due.iter().zip([first, second, third, fourth]) {
        if let Some(status) = status {
            changed |= book.note(user, status, Instant::now());
        }
    }
    if !changed {
        return None;
    }
    members.listed(Instant::now()).map(|room| room.to_string())
}

// `members_presence` asks for exactly four members at once.
const _: () = assert!(presence::MEMBER_LOOKUPS_PER_ROUND == 4);

/// A contact's presence, or `None` when it could not be read (or there is
/// no `user`). Sliding Sync (`looks_up`) asks the homeserver, within
/// [`presence::LOOKUP_TIMEOUT`]. Classic sync reads the SDK's store, which
/// keeps the newest event, also of a round before the contact was tracked;
/// no request is made.
async fn presence_of(
    client: &Client,
    user: Option<&OwnedUserId>,
    looks_up: bool,
) -> Option<Option<persephone_contracts::PresenceStatus>> {
    use matrix_sdk::ruma::api::client::presence::get_presence;
    let user = user?;
    if looks_up {
        let asked = tokio::time::timeout(
            presence::LOOKUP_TIMEOUT,
            client.send(get_presence::v3::Request::new(user.clone())),
        )
        .await;
        return match asked {
            Ok(Ok(response)) => Some(presence::status(&response.presence)),
            _ => None,
        };
    }
    let raw = client.state_store().get_presence_event(user).await.ok()??;
    let event = raw.deserialize().ok()?;
    Some(presence::status(&event.content.presence))
}

/// An incoming verification request as sync saw it: the sender, the flow ID,
/// and the room it arrived in (`None` for one from the account's own other
/// devices).
type Noted = (OwnedUserId, String, Option<OwnedRoomId>);

/// The security loop: runs the command the prompts leave and keeps the shown
/// state current, one lease per step; a lock is noticed between steps.
fn run_security(
    shared: &Arc<Shared>,
    client: Client,
    user_id: OwnedUserId,
    runtime: tokio::runtime::Handle,
) {
    // What the homeserver last said about the identity, and when to ask again.
    let mut published: Option<bool> = None;
    let mut next_query = Instant::now();
    let mut next_refresh = Instant::now();
    // A recovery-key window can outlive this session; what it reports applies
    // only while the session is still this one.
    let generation = lock(shared).generation;
    // At most one verification at a time. Requests are noted (sender, flow ID
    // and room) as they arrive during sync: from the account's own other
    // devices (no room), and from the other member of a room with two
    // members, in that room. A room request is shown only after the room's
    // member list says it is just the two of them (`contacts::may_request`),
    // read here rather than during sync so a member-list request never holds
    // up sync. The account's direct marks do not count.
    let mut flow: Option<Flow> = None;
    // The rooms whose backup keys are still to be downloaded after a
    // recovery (`backup_restore.rs`). Only this session's loop holds it.
    let mut restore = Restore::default();
    let incoming: Arc<Mutex<Option<Noted>>> = Arc::default();
    let recorder = incoming.clone();
    let own = user_id.clone();
    let handler = client.add_event_handler(move |event: ToDeviceKeyVerificationRequestEvent| {
        if event.sender == own
            && event.content.transaction_id.as_str().len() <= verification::MAX_FLOW_ID_BYTES
        {
            *guard(&recorder) = Some((own.clone(), event.content.transaction_id.to_string(), None));
        }
        std::future::ready(())
    });
    let recorder = incoming.clone();
    let own = user_id.clone();
    let room_handler =
        client.add_event_handler(move |event: OriginalSyncRoomMessageEvent, room: Room| {
            if let MessageType::VerificationRequest(request) = &event.content.msgtype
                && request.to == own
                && event.sender != own
                && event.event_id.as_str().len() <= verification::MAX_FLOW_ID_BYTES
                && room.active_members_count() == 2
            {
                *guard(&recorder) = Some((
                    event.sender.clone(),
                    event.event_id.to_string(),
                    Some(room.room_id().to_owned()),
                ));
            }
            std::future::ready(())
        });
    loop {
        if !shared.wait_open(SECURITY_TICK) {
            break;
        }
        let command = guard(&shared.security).command.take();
        let active = flow.as_ref().is_some_and(|flow| !flow.is_over());
        let waiting = guard(&incoming).is_some();
        if command.is_none() && !active && !waiting && Instant::now() < next_refresh {
            // Nothing else to do in this tick: restore one room's keys, if a
            // restore is under way. Commands, verification and the status
            // refresh come first.
            let now = Instant::now();
            if restore.wants_step(now)
                && !restore_step(
                    shared,
                    generation,
                    &mut restore,
                    now,
                    |_| backup_restore::joined_rooms(&client),
                    |lease, room| {
                        lease
                            .stores()
                            .block_on(backup_restore::restore_room(&client, room))
                    },
                )
            {
                break;
            }
            continue;
        }
        let lease = match shared.admit() {
            Ok(lease) => lease,
            Err(AdmissionError::Locked) => break,
            Err(AdmissionError::Saturated) => {
                if command.is_some() {
                    // Dropped (and its secret zeroed) if a lock came first.
                    shared.with_security(generation, |security| security.command = command);
                }
                continue;
            }
        };
        let ran = command.is_some();
        let (outcome, key, identity, recovery, private_keys, new_backup, view) =
            lease.stores().block_on(async {
                // A new request from another device replaces a finished flow.
                if flow.as_ref().is_none_or(Flow::is_over) {
                    let noted = guard(&incoming).take();
                    if let Some((sender, flow_id, room)) = noted
                        && match &room {
                            Some(room) => contacts::may_request(&client, room, &sender).await,
                            None => true,
                        }
                        && let Some(new) = verification::incoming(&client, &sender, &flow_id).await
                    {
                        flow = Some(new);
                    }
                }
                if (published.is_none() || published == Some(false)) && Instant::now() >= next_query
                {
                    if let Ok(exists) = security::query_identity(&client, &user_id).await {
                        published = Some(exists);
                    }
                    next_query = Instant::now() + IDENTITY_REQUERY;
                }
                let (outcome, key) = match command {
                    Some(SecurityCommand::SetUp { password, source }) => {
                        match security::set_up(&client, &user_id, &password).await {
                            Ok(key) => {
                                published = Some(true);
                                (None, Some((key, source)))
                            }
                            Err(failure) => {
                                // Where set-up stopped says whether the identity
                                // was uploaded; when it does not, ask.
                                published = match failure.published {
                                    Some(known) => Some(known),
                                    None => security::query_identity(&client, &user_id)
                                        .await
                                        .ok()
                                        .or(published),
                                };
                                (Some(failure.error), None)
                            }
                        }
                    }
                    Some(SecurityCommand::Recover(key)) => {
                        match security::recover(&client, &key).await {
                            Ok(()) => {
                                // A new recovery replaces a restore under way.
                                // Its first step reads the joined rooms.
                                restore = if client.encryption().backups().are_enabled().await {
                                    Restore::start(Instant::now())
                                } else {
                                    Restore::default()
                                };
                                (None, None)
                            }
                            Err(error) => (Some(error), None),
                        }
                    }
                    Some(SecurityCommand::SetUpRecovery { source }) => {
                        match security::enable_recovery(&client).await {
                            Ok(key) => (None, Some((key, source))),
                            Err(error) => (Some(error), None),
                        }
                    }
                    // A request that came in after the start was queued is
                    // kept: replacing it would leave the other device waiting.
                    Some(SecurityCommand::Verify(
                        VerifyAction::Start
                        | VerifyAction::StartContact(_)
                        | VerifyAction::StartMember(..)
                        | VerifyAction::StartDevice(_),
                    )) if flow.as_ref().is_some_and(|flow| !flow.is_over()) => (None, None),
                    Some(SecurityCommand::Verify(VerifyAction::StartDevice(device_id))) => {
                        match verification::start_device(&client, &user_id, &device_id).await {
                            Ok(new) => {
                                flow = Some(new);
                                (None, None)
                            }
                            Err(error) => (Some(error), None),
                        }
                    }
                    Some(SecurityCommand::StartNewBackup { source }) => {
                        match security::start_new_backup(&client).await {
                            Ok(key) => (None, Some((key, source))),
                            Err(error) => (Some(error), None),
                        }
                    }
                    Some(SecurityCommand::ResetRecoveryKey { source }) => {
                        match security::reset_recovery_key(&client).await {
                            Ok(key) => (None, Some((key, source))),
                            Err(error) => (Some(error), None),
                        }
                    }
                    Some(SecurityCommand::Verify(VerifyAction::StartContact(room_id))) => {
                        match verification::start_contact(&client, &room_id).await {
                            Ok(new) => {
                                flow = Some(new);
                                (None, None)
                            }
                            Err(error) => (Some(error), None),
                        }
                    }
                    Some(SecurityCommand::Verify(VerifyAction::StartMember(room_id, member))) => {
                        match verification::start_member(&client, &room_id, &member).await {
                            Ok(new) => {
                                flow = Some(new);
                                (None, None)
                            }
                            Err(error) => (Some(error), None),
                        }
                    }
                    Some(SecurityCommand::Verify(VerifyAction::Start)) => {
                        match verification::start(&client, &user_id).await {
                            Some(new) => {
                                flow = Some(new);
                                (None, None)
                            }
                            None => (Some(SecurityError::Failed), None),
                        }
                    }
                    Some(SecurityCommand::AcceptIdentity {
                        room_id,
                        user_id,
                        was_verified,
                    }) => (
                        identities::accept(&client, &room_id, &user_id, was_verified)
                            .await
                            .err(),
                        None,
                    ),
                    Some(SecurityCommand::Verify(action)) => {
                        let outcome = match flow.as_mut() {
                            Some(flow) => flow.act(&client, &action).await,
                            None => Err(SecurityError::Failed),
                        };
                        (outcome.err(), None)
                    }
                    None => (None, None),
                };
                if let Some(flow) = flow.as_mut() {
                    flow.drive().await;
                    flow.refresh_contact(&client).await;
                }
                let identity = security::identity_state(&client, &user_id, published).await;
                let recovery = security::recovery_state(&client);
                let private_keys =
                    published == Some(true) && security::holds_private_keys(&client).await;
                let new_backup = private_keys
                    && identity == IdentityState::Verified
                    && security::backup_unusable(&client, recovery).await;
                (
                    outcome,
                    key,
                    identity,
                    recovery,
                    private_keys,
                    new_backup,
                    flow.as_ref().map(Flow::view),
                )
            });
        let current = lease.commit(|| ()).is_ok();
        drop(lease);
        let published_now = if current {
            next_refresh = Instant::now() + SECURITY_REFRESH;
            shared.with_security(generation, |security| {
                // Setting up recovery over a backup this device cannot use
                // would fail (`backup_exists_on_server`); a new backup is
                // offered instead.
                let set_up = private_keys && !new_backup;
                security.can_set_up_recovery = set_up;
                let status = &mut security.status;
                status.identity = identity;
                status.recovery = recovery;
                status.verification = view;
                status.can_set_up_recovery = set_up;
                status.can_start_new_backup = new_backup;
                if ran {
                    status.operation = SecurityOperation::Idle;
                    status.error = outcome;
                }
            })
        } else {
            None
        };
        // After the status, so the result above cannot overwrite a window
        // that fails at once; and even after a lock (see the function).
        if let Some((key, source)) = key {
            show_recovery_key(shared, generation, user_id.as_str(), key, source);
        }
        if published_now.is_none() {
            break;
        }
    }
    let _context = runtime.enter();
    client.remove_event_handler(handler);
    client.remove_event_handler(room_handler);
    drop(flow);
    drop(client);
}

/// One step of `restore` at `now`, under a lease of its own
/// (`backup_restore.rs`): when a scan is due, adds the rooms `scan` finds;
/// then downloads the backup's keys for the next room with `download`.
/// Returns `false` when the security loop must stop: the session locked or
/// is no longer the one of `generation`; the restore is then ended. When no
/// lease is free, the step does nothing and the room waits for the next tick;
/// that is not a failure.
fn restore_step(
    shared: &Arc<Shared>,
    generation: u64,
    restore: &mut Restore,
    now: Instant,
    scan: impl FnOnce(&Lease) -> Vec<OwnedRoomId>,
    download: impl FnOnce(&Lease, &matrix_sdk::ruma::RoomId) -> bool,
) -> bool {
    if !restore.wants_step(now) {
        return true;
    }
    let lease = match shared.admit() {
        Ok(lease) if lease.generation() == generation => lease,
        Ok(_) | Err(AdmissionError::Locked) => {
            restore.stop();
            return false;
        }
        Err(AdmissionError::Saturated) => return true,
    };
    if restore.scan_due(now) {
        restore.add_scanned(scan(&lease), now);
    }
    let restored = restore.take_next().map(|room| download(&lease, &room));
    // A lock that began during the step ends the restore: the next lease
    // would be refused anyway, and the keys already imported stay.
    let current = lease.commit(|| ()).is_ok();
    drop(lease);
    if !current {
        restore.stop();
        return false;
    }
    if let Some(restored) = restored {
        restore.record(restored);
    }
    true
}

/// The sending loop: one message at a time in queue order, one lease per
/// send; a lock is noticed between sends.
fn run_sender(shared: &Arc<Shared>, client: Client, runtime: tokio::runtime::Handle) {
    loop {
        if !shared.wait_open(SEND_TICK) {
            break;
        }
        // A message is marked as sending only once a lease is held, so one
        // that must wait for a lease stays queued, as the page shows it.
        if !guard(&shared.outbox).has_job() {
            continue;
        }
        let lease = match shared.admit() {
            Ok(lease) => lease,
            Err(AdmissionError::Locked) => break,
            Err(AdmissionError::Saturated) => continue,
        };
        // Discarded meanwhile: the lease is dropped unused.
        let Some(job) = guard(&shared.outbox).next_job() else {
            continue;
        };
        if let Some(listener) = shared.listener() {
            listener.outbox_changed(&job.room_id);
        }
        let outcome = lease.stores().block_on(async {
            let consented = sending::consented(lease.stores(), &job.room_id).await;
            match &job.content {
                Content::Text(body, relation) => {
                    sending::send(
                        &client,
                        &job.room_id,
                        body,
                        relation.as_ref(),
                        job.transaction_id.clone(),
                        consented,
                    )
                    .await
                }
                Content::File(file) => {
                    sending::send_file(
                        &client,
                        &job.room_id,
                        file,
                        job.transaction_id.clone(),
                        consented,
                    )
                    .await
                }
                Content::Image(image) => {
                    sending::send_image(
                        &client,
                        &job.room_id,
                        image,
                        job.transaction_id.clone(),
                        consented,
                    )
                    .await
                }
            }
        });
        let current = lease.commit(|| ()).is_ok();
        drop(lease);
        if !current {
            break;
        }
        let room = guard(&shared.outbox).finish(job.local_id, outcome);
        if let (Some(room), Some(listener)) = (room, shared.listener()) {
            listener.outbox_changed(&room);
        }
    }
    let _context = runtime.enter();
    drop(client);
}

/// Shows a new recovery key in the credential source's own window, then
/// offers to save it to a file chosen in the core's own Save dialog
/// (ADR-0021). Recovery is already enabled with this key, so it is shown
/// even when a lock or sign-out began meanwhile; only the failure report is
/// dropped then. The windows wait for the user, so they have their own
/// thread; the key is zeroed when that thread ends.
fn show_recovery_key(
    shared: &Arc<Shared>,
    generation: u64,
    user_id: &str,
    key: Zeroizing<String>,
    source: Arc<dyn CredentialSource>,
) {
    let display_shared = shared.clone();
    let shown_user = user_id.to_owned();
    let spawned = std::thread::Builder::new()
        .name("core-recovery-key".into())
        .spawn(move || {
            if source.show_recovery_key(&shown_user, &key).is_err() {
                display_shared.with_security(generation, |security| {
                    security.status.error = Some(SecurityError::RecoveryKeyNotShown);
                });
                return;
            }
            let saved = match source.choose_recovery_key_file() {
                Ok(Some(path)) => recovery_file::write(&path, &key).is_ok(),
                // Not saving it is the user's choice; a platform without the
                // dialog has shown the key, which is enough.
                Ok(None) | Err(PromptError::Cancelled | PromptError::Unsupported) => true,
                Err(PromptError::Invalid | PromptError::Failed) => false,
            };
            if !saved {
                display_shared.with_security(generation, |security| {
                    security.status.error = Some(SecurityError::RecoveryKeyNotSaved);
                });
            }
        });
    if spawned.is_err() {
        shared.with_security(generation, |security| {
            security.status.error = Some(SecurityError::RecoveryKeyNotShown);
        });
    }
}

/// Leaves a verification action for the security thread if the current flow
/// and phase allow it. The operation is `Working` until the thread has run
/// it, so a second action cannot be queued while the first is with the SDK.
/// Returns whether it was queued.
fn queue_verification(security: &mut SecurityShared, action: VerifyAction) -> bool {
    let flow = security.status.verification.as_ref();
    let over = flow.is_none_or(|flow| {
        matches!(
            flow.phase,
            VerificationPhase::Done | VerificationPhase::Cancelled
        )
    });
    let allowed = match &action {
        VerifyAction::Start => security.status.identity == IdentityState::Unverified && over,
        // Only a verified device vouches for someone else, or for another
        // of the account's devices.
        VerifyAction::StartContact(_)
        | VerifyAction::StartMember(..)
        | VerifyAction::StartDevice(_) => {
            security.status.identity == IdentityState::Verified && over
        }
        VerifyAction::Accept(id) => flow
            .is_some_and(|flow| &flow.flow_id == id && flow.phase == VerificationPhase::Incoming),
        // A match is confirmed only against the seven emoji shown.
        VerifyAction::Confirm(id) => flow.is_some_and(|flow| {
            &flow.flow_id == id
                && flow.phase == VerificationPhase::Compare
                && flow.emoji.len() == verification::SAS_EMOJI
        }),
        VerifyAction::Cancel(id) => flow.is_some_and(|flow| &flow.flow_id == id) && !over,
    };
    let queued = allowed
        && security.status.operation == SecurityOperation::Idle
        && security.command.is_none();
    if queued {
        security.command = Some(SecurityCommand::Verify(action));
        security.status.operation = SecurityOperation::Working;
        security.status.error = None;
    }
    queued
}

fn security_prompt_error(error: PromptError) -> SecurityError {
    match error {
        PromptError::Cancelled => SecurityError::Cancelled,
        PromptError::Unsupported => SecurityError::Unsupported,
        PromptError::Invalid | PromptError::Failed => SecurityError::Failed,
    }
}

/// The error a failed passphrase switch reports. A prompt that gave no entry
/// leaves the profile `locked` in the store's vocabulary.
fn passphrase_error(state: StoreState) -> SecurityError {
    match state {
        StoreState::Locked => SecurityError::Cancelled,
        StoreState::Unsupported
        | StoreState::NoSessionBus
        | StoreState::NoSecretService
        | StoreState::NoDefaultKeyring
        | StoreState::NoDisplay => SecurityError::Unsupported,
        StoreState::SecretRejected => SecurityError::PassphraseRejected,
        _ => SecurityError::ProfileUnavailable,
    }
}

/// The worker's work for [`Session::set_profile_passphrase`]: asks, then
/// writes the key file under `transition` if the session of `generation` is
/// still open. Returns the error to report, `None` for success. For a session
/// that moved on nothing is written and the change is dropped.
fn switch_passphrase(
    shared: &Arc<Shared>,
    transition: &Mutex<()>,
    dir: &Path,
    protector: &dyn KeyProtector,
    unlock: &Unlock,
    generation: u64,
    on: bool,
) -> Option<SecurityError> {
    let change = match store::ask_passphrase_change(dir, protector, unlock, on) {
        Ok(change) => change,
        Err(state) => return Some(passphrase_error(state)),
    };
    let _transition = transition
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    // No lock, unlock or reset can run while this guard is held. A lock
    // during the prompt has already moved the generation on: the answer is
    // dropped (and zeroed) without a write.
    let stores = {
        let inner = lock(shared);
        (inner.generation == generation && inner.state == StoreState::Protected)
            .then(|| inner.stores.clone())
            .flatten()
    };
    let Some(stores) = stores else {
        return Some(SecurityError::Cancelled);
    };
    let written = store::apply_passphrase_change(dir, protector, unlock, change);
    // A failure after the new key file is in place still changed the
    // setting (see `store.rs`), so the files, not the result, decide.
    stores.set_passphrase(store::passphrase_on(dir));
    written.err().map(passphrase_error)
}

impl Session {
    /// A session with no profile: nothing is stored and nothing can unlock.
    pub fn not_configured() -> Self {
        Self::with_state(
            None,
            Arc::new(crate::vault::Unsupported),
            Unlock::new(Arc::new(crate::credentials::Unsupported)),
            StoreState::NotConfigured,
            None,
        )
    }

    /// A session whose profile directory could not be found. It stays
    /// `store_unavailable`: nothing can unlock, and the views stay locked
    /// instead of showing synthetic data.
    pub fn unavailable() -> Self {
        Self::with_state(
            None,
            Arc::new(crate::vault::Unsupported),
            Unlock::new(Arc::new(crate::credentials::Unsupported)),
            StoreState::StoreUnavailable,
            None,
        )
    }

    /// Opens the profile in `dir`, asking for its passphrase (or a new one)
    /// through `unlock` before returning; on failure the session starts locked
    /// with the reason as its state. A saved account is restored by
    /// [`Session::restore_account`], once a listener is set.
    pub fn open(dir: PathBuf, protector: Arc<dyn KeyProtector>, unlock: Unlock) -> Self {
        let (state, stores) = match store::open(&dir, &*protector, &unlock) {
            Ok(stores) => (StoreState::Protected, Some(Arc::new(stores))),
            Err(state) => (state, None),
        };
        let unconfirmed = stores.as_ref().is_some_and(|s| s.unconfirmed_sign_out());
        let session = Self::with_state(Some(dir), protector, unlock, state, stores);
        if unconfirmed {
            session.shared.set_status(not_revoked());
        }
        session
    }

    fn with_state(
        profile: Option<PathBuf>,
        protector: Arc<dyn KeyProtector>,
        unlock: Unlock,
        state: StoreState,
        stores: Option<Arc<Stores>>,
    ) -> Self {
        Self {
            profile,
            configured: state != StoreState::NotConfigured,
            protector,
            unlock,
            shared: Arc::new(Shared {
                inner: Mutex::new(Inner {
                    state,
                    stores,
                    generation: 0,
                    active: 0,
                    held: false,
                }),
                drained: Condvar::new(),
                status: Mutex::new(AccountStatus::signed_out()),
                health: Mutex::default(),
                account: Mutex::new(None),
                security: Mutex::default(),
                outbox: Mutex::default(),
                listener: Mutex::new(None),
                client_ran: AtomicBool::new(false),
                ended: AtomicBool::new(false),
                toasts: AtomicBool::new(false),
                toast_names: AtomicBool::new(true),
                flash: AtomicBool::new(false),
                room_call_toast: AtomicBool::new(false),
                room_call_ring: AtomicBool::new(false),
                send_typing: AtomicBool::new(false),
                send_receipts: AtomicBool::new(false),
                idle_lock_minutes: AtomicU16::new(0),
                typing: Arc::default(),
                presence: Mutex::default(),
                contacts_presence: Arc::default(),
                members_presence: Arc::default(),
            }),
            transition: Arc::new(Mutex::new(())),
        }
    }

    pub fn state(&self) -> StoreState {
        lock(&self.shared).state
    }

    /// Return observed sync metadata. No probe or SDK request runs here.
    pub fn connection_health(&self) -> ConnectionHealth {
        // Match the commit lock order. A lock transition cannot mix generations.
        let inner = lock(&self.shared);
        let status = guard(&self.shared.status);
        let health = guard(&self.shared.health);
        let empty = SyncHealth::default();
        let health =
            if inner.state == StoreState::Protected && status.state == AccountState::SignedIn {
                &*health
            } else {
                &empty
            };
        ConnectionHealth {
            account_state: status.state,
            store_state: inner.state,
            sync_mode: health.mode,
            last_attempt_at: health.last_attempt_at.and_then(UnixMillis::new),
            last_success_at: health.last_success_at.and_then(UnixMillis::new),
            consecutive_failures: health.consecutive_failures,
            retry_delay_ms: health.retry_delay_ms,
            last_error: health.last_error,
        }
    }

    /// The account's status. `presence_refused` is read from the presence
    /// writer, and only while signed in (issue 86).
    pub fn account_status(&self) -> AccountStatus {
        let mut status = guard(&self.shared.status).clone();
        status.presence_refused =
            status.state == AccountState::SignedIn && guard(&self.shared.presence).refused();
        status
    }

    /// False only for [`Session::not_configured`]: the core then serves only
    /// synthetic data and there is nothing to protect.
    pub fn is_configured(&self) -> bool {
        self.configured
    }

    pub fn set_listener(&self, listener: Arc<dyn SessionListener>) {
        *guard(&self.shared.listener) = Some(listener);
    }

    pub fn admit(&self) -> Result<Lease, AdmissionError> {
        self.shared.admit()
    }

    /// A lease together with the signed-in client, for reading views.
    pub fn with_client(&self) -> Result<Option<(Lease, Client)>, AdmissionError> {
        self.shared.with_client()
    }

    /// Admission for background work that outlives one request, such as a
    /// call: each use takes a lease and a client for one complete operation,
    /// and is `None` once the session stops admitting work. The function
    /// holds the session's shared state, never a client.
    pub fn admission(&self) -> Admission {
        let shared = self.shared.clone();
        // A call outlives a sign-out's check of the key backup: it stops
        // only when the lock closes admission.
        Arc::new(move || shared.with_client_while(true).ok().flatten())
    }

    /// Restores a saved account without a prompt and starts syncing. Does
    /// nothing when no account was saved or one is already running.
    pub fn restore_account(&self) {
        restore(&self.shared);
    }

    /// Starts signing in to `homeserver` on a worker thread and returns the
    /// status at once. The prompt runs without a lease (it may stay open for
    /// minutes); the network work holds one.
    pub fn sign_in(
        &self,
        homeserver: Homeserver,
        source: Arc<dyn CredentialSource>,
    ) -> Result<AccountStatus, AdmissionError> {
        if self.state() != StoreState::Protected {
            return Err(AdmissionError::Locked);
        }
        {
            let mut status = guard(&self.shared.status);
            if matches!(
                status.state,
                AccountState::SigningIn | AccountState::SignedIn
            ) {
                return Ok(status.clone());
            }
            *status = AccountStatus {
                presence_refused: false,
                state: AccountState::SigningIn,
                user_id: None,
                error: None,
            };
        }
        if let Some(listener) = self.shared.listener() {
            listener.session_changed();
        }
        let shared = self.shared.clone();
        // The attempt belongs to this generation. A lock while the prompt is
        // open advances it, so the attempt is abandoned even if the session
        // was unlocked again before the prompt returned.
        let started = lock(&self.shared).generation;
        let spawned = std::thread::Builder::new()
            .name("core-sign-in".into())
            .spawn(move || {
                let still_current = || {
                    let inner = lock(&shared);
                    inner.generation == started && inner.state == StoreState::Protected
                };
                let credentials = match source.ask(&homeserver.display_host()) {
                    Ok(credentials) => credentials,
                    Err(error) => {
                        shared.set_status(if still_current() {
                            failed(match error {
                                PromptError::Cancelled => SignInError::Cancelled,
                                PromptError::Unsupported => SignInError::Unsupported,
                                PromptError::Invalid | PromptError::Failed => SignInError::Failed,
                            })
                        } else {
                            AccountStatus::signed_out()
                        });
                        return;
                    }
                };
                let lease = match shared.admit() {
                    Ok(lease) if lease.generation == started => lease,
                    _ => {
                        // Locked while the prompt was open (and perhaps
                        // unlocked since): abandon the attempt, so a later
                        // sign-in prompts again instead of reusing this one.
                        shared.set_status(AccountStatus::signed_out());
                        return;
                    }
                };
                shared.client_ran.store(true, Ordering::SeqCst);
                let result = lease.stores().block_on(async {
                    let client = account::build_client(&homeserver, lease.stores()).await?;
                    match account::sign_in(&client, &homeserver, &credentials, lease.stores()).await
                    {
                        Ok(user_id) => Ok((client, user_id)),
                        Err(error) => {
                            drop(client);
                            Err(error)
                        }
                    }
                });
                drop(credentials);
                match result {
                    Ok((client, user_id)) => install(&shared, lease, client, user_id),
                    Err(error) => {
                        let current = lease.commit(|| ()).is_ok();
                        drop(lease);
                        // After a lock the failure belongs to an abandoned
                        // attempt; report it only while the session is current.
                        shared.set_status(if current {
                            failed(error)
                        } else {
                            AccountStatus::signed_out()
                        });
                    }
                }
            });
        if spawned.is_err() {
            self.shared.set_status(failed(SignInError::Failed));
        }
        Ok(self.account_status())
    }

    /// Starts signing in to `homeserver` through its OAuth 2.0 provider
    /// (ADR-0030) on a worker thread and returns the status at once, like
    /// [`Session::sign_in`]. One lease covers starting the login (the
    /// provider's page); the question in the core's own window runs with no
    /// lease held, as the password prompt does; a second lease, in the same
    /// generation, covers the redirect wait and the install. A lock in
    /// between abandons the attempt, and abandons the wait within half a
    /// second.
    pub fn sign_in_oidc(
        &self,
        homeserver: Homeserver,
        source: Arc<dyn CredentialSource>,
    ) -> Result<AccountStatus, AdmissionError> {
        if self.state() != StoreState::Protected {
            return Err(AdmissionError::Locked);
        }
        {
            let mut status = guard(&self.shared.status);
            if matches!(
                status.state,
                AccountState::SigningIn | AccountState::SignedIn
            ) {
                return Ok(status.clone());
            }
            *status = AccountStatus {
                presence_refused: false,
                state: AccountState::SigningIn,
                user_id: None,
                error: None,
            };
        }
        if let Some(listener) = self.shared.listener() {
            listener.session_changed();
        }
        let shared = self.shared.clone();
        let started = lock(&self.shared).generation;
        let spawned = std::thread::Builder::new()
            .name("core-sign-in-oidc".into())
            .spawn(move || {
                let still_current = || {
                    let inner = lock(&shared);
                    inner.generation == started && inner.state == StoreState::Protected
                };
                let admitted = || match shared.admit() {
                    Ok(lease) if lease.generation == started => Some(lease),
                    _ => None,
                };
                // Reports the end of an attempt that did not sign in.
                let end = |lease: Option<Lease>, error: SignInError| {
                    let current = lease.is_some_and(|lease| lease.commit(|| ()).is_ok());
                    shared.set_status(if current {
                        failed(error)
                    } else {
                        AccountStatus::signed_out()
                    });
                };
                // First lease: the client and the provider's page.
                let Some(lease) = admitted() else {
                    shared.set_status(AccountStatus::signed_out());
                    return;
                };
                shared.client_ran.store(true, Ordering::SeqCst);
                let runtime = lease.stores().runtime().handle().clone();
                let begun = lease.stores().block_on(async {
                    let client = account::build_client(&homeserver, lease.stores()).await?;
                    match account::start_oauth(&client).await {
                        Ok(start) => Ok((client, start)),
                        Err(error) => {
                            drop(client);
                            Err(error)
                        }
                    }
                });
                let (client, start) = match begun {
                    Ok(begun) => begun,
                    Err(error) => {
                        end(Some(lease), error);
                        return;
                    }
                };
                drop(lease);
                // Dropped inside its runtime, as everywhere else.
                let discard = |client: Client| {
                    let _context = runtime.enter();
                    drop(client);
                };
                // The question, with no lease held: it may stay open long.
                let answer =
                    match crate::oauth_login::question(&homeserver.display_host(), start.url()) {
                        None => Err(SignInError::Failed),
                        Some((caption, message)) => {
                            match source.confirm_open_link(caption, &message) {
                                Ok(true) => source
                                    .open_link(start.url().as_str())
                                    .map(|()| true)
                                    .map_err(|_| SignInError::Failed),
                                Ok(false) | Err(PromptError::Cancelled) => Ok(false),
                                Err(PromptError::Unsupported) => Err(SignInError::Unsupported),
                                Err(_) => Err(SignInError::Failed),
                            }
                        }
                    };
                // Second lease, in the same generation: a lock in between
                // abandons the attempt.
                let Some(lease) = admitted() else {
                    discard(client);
                    shared.set_status(AccountStatus::signed_out());
                    return;
                };
                match answer {
                    Ok(true) => {}
                    Ok(false) | Err(_) => {
                        lease
                            .stores()
                            .block_on(account::abort_oauth(&client, start));
                        discard(client);
                        end(Some(lease), answer.err().unwrap_or(SignInError::Cancelled));
                        return;
                    }
                }
                let result = lease.stores().block_on(async {
                    match account::finish_oauth(&client, &homeserver, lease.stores(), start, || {
                        !still_current()
                    })
                    .await
                    {
                        Ok(user_id) => Ok((client, user_id)),
                        Err(error) => {
                            drop(client);
                            Err(error)
                        }
                    }
                });
                match result {
                    Ok((client, user_id)) => install(&shared, lease, client, user_id),
                    Err(error) => {
                        let current = lease.commit(|| ()).is_ok();
                        drop(lease);
                        shared.set_status(if current {
                            failed(error)
                        } else {
                            AccountStatus::signed_out()
                        });
                    }
                }
            });
        if spawned.is_err() {
            self.shared.set_status(failed(SignInError::Failed));
        }
        Ok(self.account_status())
    }

    /// Starts registering `username` on `homeserver` on a worker thread and
    /// returns the status at once, like [`Session::sign_in`]. The name is
    /// checked first; the password and any registration token are asked for
    /// in the core's own windows, without a lease; each homeserver step holds
    /// one. A lock in between abandons the attempt. `username` must already
    /// be valid (`registration::valid_username`).
    pub fn register(
        &self,
        homeserver: Homeserver,
        username: String,
        source: Arc<dyn CredentialSource>,
    ) -> Result<AccountStatus, AdmissionError> {
        if self.state() != StoreState::Protected {
            return Err(AdmissionError::Locked);
        }
        {
            let mut status = guard(&self.shared.status);
            if matches!(
                status.state,
                AccountState::SigningIn | AccountState::SignedIn
            ) {
                return Ok(status.clone());
            }
            *status = AccountStatus {
                presence_refused: false,
                state: AccountState::SigningIn,
                user_id: None,
                error: None,
            };
        }
        if let Some(listener) = self.shared.listener() {
            listener.session_changed();
        }
        let shared = self.shared.clone();
        let started = lock(&self.shared).generation;
        let spawned = std::thread::Builder::new()
            .name("core-register".into())
            .spawn(move || {
                let outcome = register_account(&shared, started, &homeserver, &username, &*source);
                match outcome {
                    Ok((lease, client, user_id)) => install(&shared, lease, client, user_id),
                    // Abandoned by a lock: nothing to report.
                    Err(None) => shared.set_status(AccountStatus::signed_out()),
                    Err(Some(error)) => {
                        let current = {
                            let inner = lock(&shared);
                            inner.generation == started && inner.state == StoreState::Protected
                        };
                        shared.set_status(if current {
                            failed(error)
                        } else {
                            AccountStatus::signed_out()
                        });
                    }
                }
            });
        if spawned.is_err() {
            self.shared.set_status(failed(SignInError::Failed));
        }
        Ok(self.account_status())
    }

    /// Holds new work back, for a sign-out that holds one lease, and waits
    /// until `deadline` for every other lease to end. Returns false when they
    /// did not end in time or another sign-out already holds; new work is
    /// then admitted as before. On true the hold stays until
    /// [`Session::release_new_work`] or the lock closes admission.
    fn hold_new_work(&self, deadline: Instant) -> bool {
        let mut inner = lock(&self.shared);
        if inner.held {
            return false;
        }
        inner.held = true;
        while inner.active > 1 {
            let now = Instant::now();
            if now >= deadline || inner.state != StoreState::Protected {
                drop(inner);
                self.release_new_work();
                return false;
            }
            inner = self
                .shared
                .drained
                .wait_timeout(inner, deadline - now)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        true
    }

    /// Admits new work again after [`Session::hold_new_work`].
    fn release_new_work(&self) {
        lock(&self.shared).held = false;
        self.shared.drained.notify_all();
    }

    /// The start of a lock: a protected session stops admitting work, moves
    /// to the next generation and runs `announce`, once, so the page clears
    /// before anything waits. Leases already held keep running; the lock
    /// waits for them. Any other state is left as it is. The caller holds
    /// `transition`.
    fn close_admission(&self, announce: impl FnOnce()) {
        let mut inner = lock(&self.shared);
        if inner.state != StoreState::Protected {
            return;
        }
        // A sign-out's hold ends here: nothing is admitted from now on.
        inner.held = false;
        inner.state = match inner.generation.checked_add(1) {
            Some(next) => {
                inner.generation = next;
                StoreState::Locking
            }
            None => StoreState::LockFailed,
        };
        *guard(&self.shared.health) = SyncHealth::default();
        self.shared.drained.notify_all();
        drop(inner);
        announce();
    }

    /// Locks the session (see the module documentation). `announce` runs once,
    /// right after admission closes and before waiting, when this call is the
    /// one that began the lock. Returns the resulting state and, when the
    /// stores closed after a complete wait, the drain proof.
    pub fn lock(
        &self,
        timeout: Duration,
        announce: impl FnOnce(),
    ) -> (StoreState, Option<TrackedDrain>) {
        let _transition = self
            .transition
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let deadline = Instant::now() + timeout;
        self.close_admission(announce);
        let mut inner = lock(&self.shared);
        if inner.state != StoreState::Locking {
            return (inner.state, None);
        }
        while inner.active > 0 {
            let now = Instant::now();
            if now >= deadline {
                return (StoreState::Locking, None);
            }
            inner = self
                .shared
                .drained
                .wait_timeout(inner, deadline - now)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
        let stores = inner.stores.take();
        drop(inner);
        // A secret left for a command that will not run is zeroed here, and
        // unsent messages are dropped.
        *guard(&self.shared.security) = SecurityShared::default();
        guard(&self.shared.outbox).clear();
        self.shared.typing.clear();
        self.shared.contacts_presence.clear();
        self.shared.members_presence.clear();
        // No lease remains, so the sync loop is between rounds and will see
        // the lock at its next admission; join it, then drop the client inside
        // the stores' runtime before closing them.
        if let Some(account) = guard(&self.shared.account).take() {
            if let Some(sync) = account.sync {
                let _ = sync.join();
            }
            if let Some(security) = account.security {
                let _ = security.join();
            }
            if let Some(sender) = account.sender {
                let _ = sender.join();
            }
            match &stores {
                Some(stores) => {
                    let _context = stores.runtime().enter();
                    drop(account.client);
                }
                None => drop(account.client),
            }
        }
        // Each lease releases its reference before it is counted out, so with
        // no lease left the session holds the only one.
        let closed = match stores.map(Arc::try_unwrap) {
            Some(Ok(stores)) => stores.close(),
            Some(Err(still_shared)) => {
                // Something else still holds the stores: keep them, stay
                // locking, and let a later lock retry rather than failing.
                lock(&self.shared).stores = Some(still_shared);
                return (StoreState::Locking, None);
            }
            None => false,
        };
        let state = if !closed {
            StoreState::LockFailed
        } else if self.shared.client_ran.load(Ordering::SeqCst) {
            StoreState::RestartRequired
        } else {
            StoreState::Locked
        };
        lock(&self.shared).state = state;
        (state, closed.then_some(TrackedDrain { _private: () }))
    }

    /// Signs out (owner decisions, 21 October 2026): revokes the session on
    /// the homeserver if it can be reached, then deletes this device's local
    /// profile. The lock starts before the revocation request
    /// (docs/architecture/sdk-lifecycle.md): admission closes, the generation
    /// moves on and `announce` clears the page, while the request runs under
    /// the lease it was admitted with. The key goes next, so the encrypted
    /// stores are unreadable at once; then the lock finishes as usual (ending
    /// `restart_required`, since a client ran). The store files are deleted by the next start, before
    /// any client exists: the SDK's background work is not proven stopped in
    /// this process (docs/architecture/sdk-lifecycle.md), so its files are not
    /// deleted under it. A failed revocation still signs out locally and is
    /// reported as `session_not_revoked`.
    ///
    /// Signing out deletes this device's room keys. Unless `discard_keys` is
    /// set, the sign-out first makes sure they are all in the key backup
    /// (waiting up to [`security::BACKUP_UPLOAD_WAIT`] for keys not yet
    /// uploaded); when they are not, nothing changes and `KeysNotBackedUp` is
    /// returned. The check runs under the lease, before anything is recorded,
    /// and only once no other work runs: new work is held back (as
    /// `Saturated`) and the work already running gets until `timeout` to
    /// finish, so no sync round or send adds a key after the check. Work that
    /// does not finish in time, or another sign-out already checking, gives
    /// `Saturated`. A refusal admits new work again.
    ///
    /// Returns the resulting state; without a signed-in account nothing
    /// changes. A saturated session is waited for up to `timeout` (leases
    /// last one request or one sync round); after that the sign-out has not
    /// started and `Saturated` is returned.
    pub fn sign_out(
        &self,
        timeout: Duration,
        discard_keys: bool,
        announce: impl FnOnce(),
    ) -> Result<StoreState, SignOutRefused> {
        let Some(dir) = self.profile.clone() else {
            return Ok(self.state());
        };
        let deadline = Instant::now() + timeout;
        let mut announce = Some(announce);
        let (began, revoked) = loop {
            match self.with_client() {
                Ok(Some((lease, client))) => {
                    // Before anything changes: refusing here leaves the
                    // account signed in, with its keys. A sync round or a
                    // send can still add room keys, so new work is held back
                    // and running work finishes first; the hold lasts until
                    // the lock below closes admission.
                    if !discard_keys {
                        if !self.hold_new_work(deadline) {
                            return Err(SignOutRefused::Saturated);
                        }
                        if !lease.stores().block_on(security::keys_backed_up(
                            &client,
                            lease.stores(),
                            security::BACKUP_UPLOAD_WAIT,
                        )) {
                            self.release_new_work();
                            return Err(SignOutRefused::KeysNotBackedUp);
                        }
                    }
                    // Before the request: an interrupted sign-out must never
                    // restore this account on the next start.
                    let began = store::begin_sign_out(&dir).is_ok();
                    // The lock starts now, not after the request: nothing new
                    // is admitted and the page clears while it runs. This
                    // lease was admitted first, so the request still runs and
                    // the lock below waits for it.
                    {
                        let _transition = self
                            .transition
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        if let Some(announce) = announce.take() {
                            self.close_admission(announce);
                        }
                    }
                    let revoked = lease.stores().block_on(client.logout()).is_ok();
                    break (began, revoked);
                }
                Ok(None) | Err(AdmissionError::Locked) => return Ok(self.state()),
                Err(AdmissionError::Saturated) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(AdmissionError::Saturated) => return Err(SignOutRefused::Saturated),
            }
        };
        let marked = store::mark_signed_out(&dir, revoked).is_ok() && began;
        // Admission closed above, so this only waits and finishes the lock.
        let (state, _) = self.lock(timeout, || {});
        // The sync loop has been joined, so this status is not overwritten.
        self.shared.set_status(AccountStatus {
            presence_refused: false,
            state: AccountState::SignedOut,
            user_id: None,
            error: if !marked {
                Some(SignInError::Failed)
            } else if !revoked {
                Some(SignInError::SessionNotRevoked)
            } else {
                None
            },
        });
        Ok(state)
    }

    /// Whether the homeserver ended the session and
    /// [`Session::finish_ended`] has not finished it yet.
    pub fn has_ended(&self) -> bool {
        self.shared.ended.load(Ordering::SeqCst)
    }

    /// Finishes a session the homeserver ended (`account::session_ended`):
    /// deletes this device's local profile as [`Session::sign_out`] does, but
    /// asks the homeserver nothing, since it already ended the session. The
    /// marker records the session as revoked, so the next start wipes the
    /// profile without a warning and opens a new, empty one.
    ///
    /// Returns `None` when no session ended. A lock that has not finished in
    /// `timeout` leaves the end waiting, and the next call goes on with it.
    pub fn finish_ended(&self, timeout: Duration, announce: impl FnOnce()) -> Option<StoreState> {
        if !self.has_ended() {
            return None;
        }
        let Some(dir) = self.profile.clone() else {
            self.shared.ended.store(false, Ordering::SeqCst);
            return None;
        };
        let marked = store::mark_signed_out(&dir, true).is_ok();
        let (state, _) = self.lock(timeout, announce);
        if state == StoreState::Locking {
            return Some(state);
        }
        self.shared.ended.store(false, Ordering::SeqCst);
        // The sync loop has stopped, so this status is not overwritten.
        self.shared.set_status(AccountStatus {
            presence_refused: false,
            state: AccountState::SignedOut,
            user_id: None,
            error: Some(if marked {
                SignInError::SessionEnded
            } else {
                SignInError::Failed
            }),
        });
        Some(state)
    }

    /// Queues a message for the signed-in account. The room and body were
    /// checked by the caller; whether the account is in the room and whether
    /// the room needs consent are decided when it is sent.
    pub fn send_message(
        &self,
        room_id: &str,
        body: Zeroizing<String>,
        relation: Option<crate::outbox::Relation>,
    ) -> Result<PendingMessage, SendRefusal> {
        if guard(&self.shared.account).is_none() {
            return Err(SendRefusal::Unavailable);
        }
        let queued = {
            // Held while queueing: a lock changes the state under it before it
            // clears the outbox, so nothing queued here outlives a lock.
            let inner = lock(&self.shared);
            if inner.state != StoreState::Protected {
                return Err(SendRefusal::Unavailable);
            }
            guard(&self.shared.outbox).queue(room_id, body, relation)
        }
        .ok_or(SendRefusal::Full)?;
        if let Some(listener) = self.shared.listener() {
            listener.outbox_changed(room_id);
        }
        Ok(queued)
    }

    /// Queues a picked file for the signed-in account, like
    /// [`Session::send_image`] (ADR-0029).
    pub fn send_file(
        &self,
        room_id: &str,
        file: Arc<crate::files::FileUpload>,
    ) -> Result<PendingMessage, SendRefusal> {
        if guard(&self.shared.account).is_none() {
            return Err(SendRefusal::Unavailable);
        }
        let queued = {
            // As for text: nothing queued here outlives a lock.
            let inner = lock(&self.shared);
            if inner.state != StoreState::Protected {
                return Err(SendRefusal::Unavailable);
            }
            guard(&self.shared.outbox).queue_file(room_id, file)
        }
        .ok_or(SendRefusal::Full)?;
        if let Some(listener) = self.shared.listener() {
            listener.outbox_changed(room_id);
        }
        Ok(queued)
    }

    /// Queues a picked image for the signed-in account, like
    /// [`Session::send_message`]. `Full` while another image is unsent.
    pub fn send_image(
        &self,
        room_id: &str,
        image: Arc<ImageUpload>,
    ) -> Result<PendingMessage, SendRefusal> {
        if guard(&self.shared.account).is_none() {
            return Err(SendRefusal::Unavailable);
        }
        let queued = {
            // As for text: nothing queued here outlives a lock.
            let inner = lock(&self.shared);
            if inner.state != StoreState::Protected {
                return Err(SendRefusal::Unavailable);
            }
            guard(&self.shared.outbox).queue_image(room_id, image)
        }
        .ok_or(SendRefusal::Full)?;
        if let Some(listener) = self.shared.listener() {
            listener.outbox_changed(room_id);
        }
        Ok(queued)
    }

    /// The generation of the open session, or `None` while it is not open.
    /// A lock advances it before anything else.
    pub fn open_generation(&self) -> Option<u64> {
        self.shared.open_generation()
    }

    /// Whether work admitted in `generation` may go on: the session is still
    /// the open one of `generation` and no sign-out holds new work back. Long
    /// work, such as a room join, checks this and stops when it is false, so
    /// a lock or a sign-out need not wait for it.
    pub fn may_continue(&self, generation: u64) -> bool {
        let inner = lock(&self.shared);
        inner.state == StoreState::Protected && inner.generation == generation && !inner.held
    }

    /// The room's messages sent from this device in this session.
    pub fn pending_messages(&self, room_id: &str) -> Vec<PendingMessage> {
        guard(&self.shared.outbox).for_room(room_id)
    }

    /// Queues a failed or unknown message again, with its transaction ID.
    pub fn retry_message(&self, local_id: u32) -> bool {
        let room = guard(&self.shared.outbox).retry(local_id);
        self.outbox_changed(room)
    }

    /// Drops a message that is not being sent.
    pub fn discard_message(&self, local_id: u32) -> bool {
        let room = guard(&self.shared.outbox).discard(local_id);
        self.outbox_changed(room)
    }

    fn outbox_changed(&self, room: Option<String>) -> bool {
        let Some(room) = room else {
            return false;
        };
        if let Some(listener) = self.shared.listener() {
            listener.outbox_changed(&room);
        }
        true
    }

    /// Records the user's consent to send unencrypted messages in a room.
    /// `Ok(false)` when the consent list is full.
    pub fn allow_unencrypted(&self, room_id: &str) -> Result<bool, AdmissionError> {
        if guard(&self.shared.account).is_none() {
            return Err(AdmissionError::Locked);
        }
        let lease = self.shared.admit()?;
        let allowed = lease
            .stores()
            .block_on(sending::allow_plaintext(lease.stores(), room_id));
        Ok(allowed && lease.commit(|| ()).is_ok())
    }

    /// This account's settings. `Ok(None)` when the store cannot be read.
    pub fn account_settings(&self) -> Result<Option<AccountSettings>, AdmissionError> {
        if guard(&self.shared.account).is_none() {
            return Err(AdmissionError::Locked);
        }
        let lease = self.shared.admit()?;
        Ok(lease.stores().block_on(settings::load(lease.stores())))
    }

    /// Whether the account's settings send typing notices (ADR-0023).
    pub fn sends_typing(&self) -> bool {
        self.shared.send_typing.load(Ordering::SeqCst)
    }

    /// Whether the account's settings send public read receipts (ADR-0023).
    pub fn sends_read_receipts(&self) -> bool {
        self.shared.send_receipts.load(Ordering::SeqCst)
    }

    /// The account's idle lock in minutes, 0 when off (ADR-0025). It stays
    /// as last loaded while the profile is locked or signed out, which is
    /// harmless: only an open profile can be locked.
    ///
    /// The lock needs the profile passphrase to reopen, so the idle lock is
    /// off (0) while the profile has none, whatever was saved (ADR-0050).
    pub fn idle_lock_minutes(&self) -> u16 {
        let minutes = self.shared.idle_lock_minutes.load(Ordering::SeqCst);
        let passphrase = lock(&self.shared)
            .stores
            .as_ref()
            .is_some_and(|stores| stores.passphrase());
        if passphrase { minutes } else { 0 }
    }

    /// Who is typing in each room, from the sync.
    pub fn typing(&self) -> &activity::Typing {
        &self.shared.typing
    }

    /// The presence of the direct-message contacts (ADR-0057).
    pub fn contacts_presence(&self) -> &presence::Book {
        &self.shared.contacts_presence
    }

    /// The presence of the members the member panel last listed.
    pub fn members_presence(&self) -> &presence::Members {
        &self.shared.members_presence
    }

    /// Replaces this account's settings. `Ok(false)` when the store could
    /// not be written.
    pub fn set_account_settings(&self, value: AccountSettings) -> Result<bool, AdmissionError> {
        if guard(&self.shared.account).is_none() {
            return Err(AdmissionError::Locked);
        }
        let lease = self.shared.admit()?;
        let saved = lease
            .stores()
            .block_on(settings::save(lease.stores(), value));
        // Whether the new settings ended a presence refusal, once committed.
        let committed = if saved {
            lease
                .commit(|| {
                    let shared = &self.shared;
                    shared
                        .toasts
                        .store(value.desktop_notifications, Ordering::SeqCst);
                    shared
                        .toast_names
                        .store(value.notification_names, Ordering::SeqCst);
                    shared.flash.store(value.flash_taskbar, Ordering::SeqCst);
                    shared
                        .room_call_toast
                        .store(value.room_call_toast, Ordering::SeqCst);
                    shared
                        .room_call_ring
                        .store(value.room_call_ring, Ordering::SeqCst);
                    shared
                        .send_typing
                        .store(value.send_typing, Ordering::SeqCst);
                    shared
                        .send_receipts
                        .store(value.send_read_receipts, Ordering::SeqCst);
                    shared
                        .idle_lock_minutes
                        .store(value.idle_lock_minutes, Ordering::SeqCst);
                    let mut writer = guard(&shared.presence);
                    let refused = writer.refused();
                    writer.configure(value.share_presence, value.presence);
                    refused && !writer.refused()
                })
                .ok()
        } else {
            None
        };
        if committed == Some(true) {
            self.shared.presence_refusal_changed();
        }
        Ok(committed.is_some())
    }

    /// The signed-in account's user ID and its homeserver as the prompts
    /// name it, or `None` without one.
    pub fn account_names(&self) -> Option<(String, String)> {
        guard(&self.shared.account)
            .as_ref()
            .map(|account| (account.user_id.clone(), account.host.clone()))
    }

    /// The account's encryption state; `unknown` without a signed-in account.
    /// `profile_passphrase` is the profile's own: the open stores say so;
    /// for a closed profile it is whether `store-key.v2` exists, read from
    /// disk because the session keeps no copy that could go stale across a
    /// reset. No profile (demo, unavailable) has none.
    pub fn security_status(&self) -> SecurityStatus {
        let mut status = guard(&self.shared.security).status.clone();
        let open = lock(&self.shared)
            .stores
            .as_ref()
            .map(|stores| stores.passphrase());
        status.profile_passphrase =
            open.unwrap_or_else(|| self.profile.as_deref().is_some_and(store::passphrase_on));
        status
    }

    /// Starts setting up encryption for an account without an identity: the
    /// core asks for the password in its own window, then the security thread
    /// sets up cross-signing and recovery and shows the recovery key. Does
    /// nothing unless the account is known to have no identity and nothing
    /// else is running. Returns the status at once.
    pub fn set_up_encryption(&self, source: Arc<dyn CredentialSource>) -> SecurityStatus {
        self.start_secret_operation(
            |status| status.identity == IdentityState::None,
            SecurityOperation::WaitingForPassword,
            source,
            |prompt_source, user_id, host| {
                prompt_source
                    .ask_secret(SecretPrompt::Password { user_id, host })
                    .map(|password| SecurityCommand::SetUp {
                        password,
                        source: prompt_source.clone(),
                    })
            },
        )
    }

    /// Starts opening secret storage with the recovery key, asked in the
    /// core's own window: it verifies a device that is not verified yet, and
    /// gives a verified device whose recovery is incomplete (verified by
    /// another device, say) the stored secrets it lacks, such as the key
    /// backup's key. Does nothing otherwise, or while something else runs.
    pub fn recover_with_key(&self, source: Arc<dyn CredentialSource>) -> SecurityStatus {
        self.start_secret_operation(
            |status| {
                status.identity == IdentityState::Unverified
                    || (status.identity == IdentityState::Verified
                        && status.recovery == RecoveryState::Incomplete)
            },
            SecurityOperation::WaitingForRecoveryKey,
            source,
            |prompt_source, user_id, _host| {
                prompt_source
                    .ask_secret(SecretPrompt::RecoveryKey { user_id })
                    .map(SecurityCommand::Recover)
            },
        )
    }

    /// Starts setting up recovery alone, for a published identity whose
    /// private keys this device holds and whose recovery is not set up (an
    /// earlier attempt failed). Needs no password; the new recovery key is
    /// shown in the core's own window.
    pub fn set_up_recovery(&self, source: Arc<dyn CredentialSource>) -> SecurityStatus {
        let Some(generation) = self.shared.open_generation() else {
            return self.security_status();
        };
        if guard(&self.shared.account).is_none() {
            return self.security_status();
        }
        self.shared.with_security(generation, |security| {
            if security.can_set_up_recovery
                && security.status.recovery == RecoveryState::Disabled
                && security.status.operation == SecurityOperation::Idle
                && security.command.is_none()
            {
                security.command = Some(SecurityCommand::SetUpRecovery { source });
                security.status.operation = SecurityOperation::Working;
                security.status.error = None;
            }
        });
        self.security_status()
    }

    /// Starts, accepts, confirms or cancels a verification with another of
    /// the account's devices or with a contact. Verifying this device is
    /// offered only while it is not verified yet, and verifying a contact only
    /// once it is; the others need the current flow's ID and the right phase.
    /// Returns the status at once.
    pub fn verify(&self, action: VerifyAction) -> SecurityStatus {
        let Some(generation) = self.shared.open_generation() else {
            return self.security_status();
        };
        if guard(&self.shared.account).is_none() {
            return self.security_status();
        }
        self.shared
            .with_security(generation, |security| queue_verification(security, action));
        self.security_status()
    }

    /// Asks in the core's own window whether to accept `user_id`'s new
    /// identity in `room_id` (ADR-0007), then leaves the command for the
    /// security thread, which checks the change again before applying it.
    /// The caller has checked that the change exists and how; the window
    /// runs on its own thread without a lease, like the secret prompts, and
    /// an answer given after a lock is dropped. Does nothing while another
    /// operation runs.
    pub fn accept_identity(
        &self,
        room_id: String,
        user_id: OwnedUserId,
        was_verified: bool,
        source: Arc<dyn CredentialSource>,
    ) -> SecurityStatus {
        if guard(&self.shared.account).is_none() {
            return self.security_status();
        }
        let Some(started) = self.shared.open_generation() else {
            return self.security_status();
        };
        let accepted = self.shared.with_security(started, |security| {
            let free =
                security.status.operation == SecurityOperation::Idle && security.command.is_none();
            if free {
                security.status.operation = SecurityOperation::WaitingForConfirmation;
                security.status.error = None;
            }
            free
        });
        if accepted != Some(true) {
            return self.security_status();
        }
        let shared = self.shared.clone();
        let spawned = std::thread::Builder::new()
            .name("core-identity-prompt".into())
            .spawn(move || {
                let answer = source.confirm_identity_change(user_id.as_str(), was_verified);
                shared.with_security(started, |security| match answer {
                    Ok(true) => {
                        security.command = Some(SecurityCommand::AcceptIdentity {
                            room_id,
                            user_id,
                            was_verified,
                        });
                        security.status.operation = SecurityOperation::Working;
                    }
                    Ok(false) => {
                        security.status.operation = SecurityOperation::Idle;
                        security.status.error = Some(SecurityError::Cancelled);
                    }
                    Err(error) => {
                        security.status.operation = SecurityOperation::Idle;
                        security.status.error = Some(security_prompt_error(error));
                    }
                });
            });
        if spawned.is_err() {
            self.shared.with_security(started, |security| {
                security.status.operation = SecurityOperation::Idle;
                security.status.error = Some(SecurityError::Failed);
            });
        }
        self.security_status()
    }

    /// Starts replacing the recovery key (ADR-0021), for a verified device
    /// whose recovery is set up: the core warns in its own window that the
    /// old key stops working, and only an explicit yes leaves the command for
    /// the security thread, which shows the new key and offers to save it.
    /// The window runs on its own thread without a lease, like the identity
    /// question. Does nothing while another operation runs.
    pub fn change_recovery_key(&self, source: Arc<dyn CredentialSource>) -> SecurityStatus {
        if guard(&self.shared.account).is_none() {
            return self.security_status();
        }
        let Some(started) = self.shared.open_generation() else {
            return self.security_status();
        };
        let accepted = self.shared.with_security(started, |security| {
            let free = security.status.identity == IdentityState::Verified
                && security.status.recovery == RecoveryState::Enabled
                && security.status.operation == SecurityOperation::Idle
                && security.command.is_none();
            if free {
                security.status.operation = SecurityOperation::WaitingForConfirmation;
                security.status.error = None;
            }
            free
        });
        if accepted != Some(true) {
            return self.security_status();
        }
        let shared = self.shared.clone();
        let spawned = std::thread::Builder::new()
            .name("core-recovery-change".into())
            .spawn(move || {
                let answer = source.confirm_recovery_key_change();
                shared.with_security(started, |security| match answer {
                    Ok(true) => {
                        security.command = Some(SecurityCommand::ResetRecoveryKey { source });
                        security.status.operation = SecurityOperation::Working;
                    }
                    Ok(false) => {
                        security.status.operation = SecurityOperation::Idle;
                        security.status.error = Some(SecurityError::Cancelled);
                    }
                    Err(error) => {
                        security.status.operation = SecurityOperation::Idle;
                        security.status.error = Some(security_prompt_error(error));
                    }
                });
            });
        if spawned.is_err() {
            self.shared.with_security(started, |security| {
                security.status.operation = SecurityOperation::Idle;
                security.status.error = Some(SecurityError::Failed);
            });
        }
        self.security_status()
    }

    /// Starts deleting the homeserver's key backup and starting a new one
    /// (ADR-0040), for a verified device that holds the account's private
    /// keys but cannot use the backup (`can_start_new_backup`). The core warns
    /// in its own window that nothing can undo it, and only an explicit yes
    /// leaves the command for the security thread, which checks the backup
    /// again, then shows the new recovery key and offers to save it. The
    /// window runs on its own thread without a lease. Does nothing while
    /// another operation runs.
    pub fn start_new_backup(&self, source: Arc<dyn CredentialSource>) -> SecurityStatus {
        if guard(&self.shared.account).is_none() {
            return self.security_status();
        }
        let Some(started) = self.shared.open_generation() else {
            return self.security_status();
        };
        let accepted = self.shared.with_security(started, |security| {
            let free = security.status.can_start_new_backup
                && security.status.operation == SecurityOperation::Idle
                && security.command.is_none();
            if free {
                security.status.operation = SecurityOperation::WaitingForConfirmation;
                security.status.error = None;
            }
            free
        });
        if accepted != Some(true) {
            return self.security_status();
        }
        let shared = self.shared.clone();
        let spawned = std::thread::Builder::new()
            .name("core-new-backup".into())
            .spawn(move || {
                let answer = source.confirm_new_backup();
                shared.with_security(started, |security| match answer {
                    Ok(true) => {
                        security.command = Some(SecurityCommand::StartNewBackup { source });
                        security.status.operation = SecurityOperation::Working;
                    }
                    Ok(false) => {
                        security.status.operation = SecurityOperation::Idle;
                        security.status.error = Some(SecurityError::Cancelled);
                    }
                    Err(error) => {
                        security.status.operation = SecurityOperation::Idle;
                        security.status.error = Some(security_prompt_error(error));
                    }
                });
            });
        if spawned.is_err() {
            self.shared.with_security(started, |security| {
                security.status.operation = SecurityOperation::Idle;
                security.status.error = Some(SecurityError::Failed);
            });
        }
        self.security_status()
    }

    /// Asks for a secret on a prompt thread without a lease, then leaves the
    /// command for the security thread, unless the session was locked (and
    /// perhaps unlocked) meanwhile.
    fn start_secret_operation(
        &self,
        allowed: impl FnOnce(&SecurityStatus) -> bool,
        waiting: SecurityOperation,
        source: Arc<dyn CredentialSource>,
        ask: impl FnOnce(&Arc<dyn CredentialSource>, &str, &str) -> Result<SecurityCommand, PromptError>
        + Send
        + 'static,
    ) -> SecurityStatus {
        let (user_id, host) = match guard(&self.shared.account).as_ref() {
            Some(account) => (account.user_id.clone(), account.host.clone()),
            None => return self.security_status(),
        };
        let Some(started) = self.shared.open_generation() else {
            return self.security_status();
        };
        let accepted = self.shared.with_security(started, |security| {
            let free = allowed(&security.status)
                && security.status.operation == SecurityOperation::Idle
                && security.command.is_none();
            if free {
                security.status.operation = waiting;
                security.status.error = None;
            }
            free
        });
        if accepted != Some(true) {
            return self.security_status();
        }
        let shared = self.shared.clone();
        let spawned = std::thread::Builder::new()
            .name("core-secret-prompt".into())
            .spawn(move || {
                // After a lock (and perhaps an unlock) nothing is written: a
                // secret is dropped and zeroed here, and the lock reset the
                // status.
                match ask(&source, &user_id, &host) {
                    Ok(command) => {
                        shared.with_security(started, |security| {
                            security.command = Some(command);
                            security.status.operation = SecurityOperation::Working;
                        });
                    }
                    Err(error) => {
                        shared.with_security(started, |security| {
                            security.status.operation = SecurityOperation::Idle;
                            security.status.error = Some(security_prompt_error(error));
                        });
                    }
                }
            });
        if spawned.is_err() {
            self.shared.with_security(started, |security| {
                security.status.operation = SecurityOperation::Idle;
                security.status.error = Some(SecurityError::Failed);
            });
        }
        self.security_status()
    }

    /// Starts turning the profile passphrase on or off (ADR-0050). Does
    /// nothing, and replies with the status as it is, unless the profile is
    /// open, `on` differs from the current setting and no other security
    /// operation runs. The core asks in its own window on a thread without a
    /// lease, so the serving loop and a lock are never held up by the prompt.
    /// Its answer is written under `transition` and only if the same session
    /// is still open: after a lock nothing is written. Replies at once; the
    /// result arrives as a security change.
    pub fn set_profile_passphrase(
        &self,
        on: bool,
        source: Arc<dyn CredentialSource>,
    ) -> SecurityStatus {
        let Some(dir) = self.profile.clone() else {
            return self.security_status();
        };
        let started = {
            let inner = lock(&self.shared);
            match &inner.stores {
                Some(stores)
                    if inner.state == StoreState::Protected && stores.passphrase() != on =>
                {
                    Some(inner.generation)
                }
                _ => None,
            }
        };
        let Some(started) = started else {
            return self.security_status();
        };
        let accepted = self.shared.with_security(started, |security| {
            let free =
                security.status.operation == SecurityOperation::Idle && security.command.is_none();
            if free {
                security.status.operation = SecurityOperation::WaitingForPassphrase;
                security.status.error = None;
            }
            free
        });
        if accepted != Some(true) {
            return self.security_status();
        }
        let shared = self.shared.clone();
        let transition = self.transition.clone();
        let protector = self.protector.clone();
        let unlock = Unlock {
            source,
            kdf: self.unlock.kdf,
            backoff: self.unlock.backoff,
        };
        let spawned = std::thread::Builder::new()
            .name("core-profile-passphrase".into())
            .spawn(move || {
                // A panic in a prompt or the vault must not leave the
                // operation waiting for good.
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    switch_passphrase(
                        &shared,
                        &transition,
                        &dir,
                        &*protector,
                        &unlock,
                        started,
                        on,
                    )
                }))
                .unwrap_or(Some(SecurityError::Failed));
                shared.with_security(started, |security| {
                    security.status.operation = SecurityOperation::Idle;
                    security.status.error = outcome;
                });
            });
        if spawned.is_err() {
            self.shared.with_security(started, |security| {
                security.status.operation = SecurityOperation::Idle;
                security.status.error = Some(SecurityError::Failed);
            });
        }
        self.security_status()
    }

    /// Starts reopening a locked session: replies `unlocking` at once, then
    /// asks for the passphrase on a worker thread, opens the stores, restores
    /// a saved account and announces the result. A session that failed to
    /// open may retry; `lock_failed`, `restart_required`, `locking`,
    /// `unlocking` and an unconfigured session cannot unlock, and get their
    /// state back unchanged.
    pub fn unlock(&self) -> StoreState {
        let _transition = self
            .transition
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = self.state();
        let Some(dir) = self.profile.clone() else {
            return current;
        };
        match current {
            StoreState::Protected
            | StoreState::Locking
            | StoreState::Unlocking
            | StoreState::LockFailed
            | StoreState::RestartRequired
            | StoreState::NotConfigured => return current,
            _ => {}
        }
        self.open_in_background(dir, current, |dir, protector, unlock, _| {
            Some(store::open(dir, protector, unlock))
        })
    }

    /// Starts resetting the profile, for a forgotten passphrase (ADR-0006).
    /// Only a closed profile that no Matrix client used in this process can
    /// be reset. Replies `unlocking` at once; the worker shows the core's own
    /// warning, and only an explicit yes deletes the profile, after which a
    /// new passphrase is asked for a new, empty profile. Any other answer
    /// puts the session back as it was.
    pub fn reset_profile(&self) -> StoreState {
        let _transition = self
            .transition
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = self.state();
        let Some(dir) = self.profile.clone() else {
            return current;
        };
        let closed = matches!(
            current,
            StoreState::Locked
                | StoreState::SecretRejected
                | StoreState::KeyMissing
                | StoreState::KeyUnreadable
                | StoreState::KeyRejected
                | StoreState::StoreUnavailable
        );
        if !closed || self.shared.client_ran.load(Ordering::SeqCst) {
            return current;
        }
        self.open_in_background(dir, current, |dir, protector, unlock, shared| {
            if unlock.source.confirm_reset() != Ok(true) {
                return None;
            }
            Some(store::reset(dir).and_then(|had_data| {
                // The access token was in the deleted store, so the
                // homeserver was not told.
                if had_data {
                    shared.set_status(not_revoked());
                }
                store::open(dir, protector, unlock)
            }))
        })
    }

    /// Moves the session to `unlocking` and runs `open` on a worker thread
    /// without the transition lock, so an open prompt blocks no other call;
    /// `unlocking` refuses every other transition meanwhile. `None` from
    /// `open` puts the session back in `previous`. A panic in `open` (a
    /// prompt, the vault or a store) ends in `store_unavailable`, closed and
    /// retryable, instead of leaving the session `unlocking` for good.
    fn open_in_background(
        &self,
        dir: PathBuf,
        previous: StoreState,
        open: impl FnOnce(
            &Path,
            &dyn KeyProtector,
            &Unlock,
            &Arc<Shared>,
        ) -> Option<Result<Stores, StoreState>>
        + Send
        + 'static,
    ) -> StoreState {
        lock(&self.shared).state = StoreState::Unlocking;
        let shared = self.shared.clone();
        let protector = self.protector.clone();
        let unlock = self.unlock.clone();
        let spawned = std::thread::Builder::new()
            .name("core-unlock".into())
            .spawn(move || {
                // Anything `open` held (stores, the profile lock) is dropped
                // while the panic unwinds, before the state is published.
                let opened = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    open(&dir, &*protector, &unlock, &shared)
                }));
                match opened {
                    Ok(Some(opened)) => finish_open(&shared, opened),
                    Ok(None) => {
                        lock(&shared).state = previous;
                        if let Some(listener) = shared.listener() {
                            listener.session_changed();
                        }
                    }
                    Err(_) => finish_open(&shared, Err(StoreState::StoreUnavailable)),
                }
            });
        if spawned.is_err() {
            lock(&self.shared).state = previous;
            return previous;
        }
        StoreState::Unlocking
    }
}

/// Publishes the result of an unlock or reset, then restores a saved account.
/// No listener runs before the state and stores are published together, so
/// a listener that panics cannot leave the session `unlocking`.
fn finish_open(shared: &Arc<Shared>, opened: Result<Stores, StoreState>) {
    let (state, stores) = match opened {
        Ok(stores) => (StoreState::Protected, Some(Arc::new(stores))),
        Err(state) => (state, None),
    };
    if stores.as_ref().is_some_and(|s| s.unconfirmed_sign_out()) {
        // Announced with the state change below.
        *guard(&shared.status) = not_revoked();
    }
    {
        let mut inner = lock(shared);
        inner.state = state;
        inner.stores = stores;
    }
    if let Some(listener) = shared.listener() {
        listener.session_changed();
    }
    if state == StoreState::Protected {
        restore(shared);
    }
}

/// Restores a saved account without a prompt and starts syncing. Does
/// nothing when no account was saved or one is already running.
fn restore(shared: &Arc<Shared>) {
    if guard(&shared.account).is_some() {
        return;
    }
    let Ok(lease) = shared.admit() else {
        return;
    };
    let restored = lease.stores().block_on(async {
        let result = account::restore(lease.stores()).await;
        if !matches!(result, Ok(None)) {
            shared.client_ran.store(true, Ordering::SeqCst);
        }
        result
    });
    match restored {
        Ok(Some((client, user_id))) => install(shared, lease, client, user_id),
        Ok(None) => {}
        Err(error) => shared.set_status(failed(error)),
    }
}

/// The account after a sign-out whose revocation was not confirmed.
fn not_revoked() -> AccountStatus {
    AccountStatus {
        presence_refused: false,
        state: AccountState::SignedOut,
        user_id: None,
        error: Some(SignInError::SessionNotRevoked),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// GIVEN status changes WHEN compared THEN only a change that keeps the
    /// same signed-in account, such as a sync error or its recovery, keeps
    /// the account; a sign-out, a failure or another user ends it.
    #[test]
    fn given_status_changes_then_only_the_same_signed_in_account_continues() {
        let alice = signed_in("@alice:s", None);
        let alice_error = signed_in("@alice:s", Some(SignInError::Failed));
        assert!(same_signed_in_account(&alice, &alice_error));
        assert!(same_signed_in_account(&alice_error, &alice));
        for after in [
            AccountStatus::signed_out(),
            failed(SignInError::Failed),
            not_revoked(),
            signed_in("@bob:s", None),
        ] {
            assert!(!same_signed_in_account(&alice, &after), "{after:?}");
        }
        assert!(!same_signed_in_account(
            &AccountStatus::signed_out(),
            &alice
        ));
        // A user ID that cannot be shown is not proof of the same account.
        let hidden = signed_in(&"x".repeat(256), None);
        assert!(!same_signed_in_account(&hidden, &hidden));
    }

    fn unverified() -> SecurityShared {
        let mut security = SecurityShared::default();
        security.status.identity = IdentityState::Unverified;
        security.status.operation = SecurityOperation::Idle;
        security
    }

    fn flow(phase: VerificationPhase) -> Option<VerificationView> {
        // A comparison always carries its seven emoji.
        let emoji = if phase == VerificationPhase::Compare {
            vec![
                SasEmoji {
                    symbol: "x".into(),
                    description: "X".into(),
                };
                verification::SAS_EMOJI
            ]
        } else {
            Vec::new()
        };
        Some(VerificationView {
            flow_id: "f1".into(),
            phase,
            emoji,
            other_device: None,
            contact: None,
        })
    }

    /// Exercise the production sync loop and its generation-fenced publisher.
    /// The SDK client uses a synthetic account and a loopback HTTP fixture.
    #[test]
    fn given_real_sync_rounds_then_connection_health_reports_failure_and_recovery() {
        use std::sync::atomic::AtomicUsize;
        use wiremock::{
            Mock, MockServer, Request, Respond, ResponseTemplate,
            matchers::{method, path_regex},
        };

        #[derive(Clone)]
        struct SyncResponse {
            fail: Arc<AtomicBool>,
            requests: Arc<AtomicUsize>,
        }
        impl Respond for SyncResponse {
            /// Serve controlled sync success or failure and count each production-loop request.
            fn respond(&self, _: &Request) -> ResponseTemplate {
                let round = self.requests.fetch_add(1, Ordering::SeqCst);
                if self.fail.load(Ordering::SeqCst) {
                    ResponseTemplate::new(503).set_body_json(serde_json::json!({
                        "errcode":"M_UNKNOWN", "error":"synthetic failure"
                    }))
                } else {
                    ResponseTemplate::new(200).set_body_json(serde_json::json!({
                        "next_batch": format!("round-{round}"), "rooms": {},
                        "device_lists": {"changed":[], "left":[]},
                        "device_one_time_keys_count": {}
                    }))
                }
            }
        }
        let server_runtime = tokio::runtime::Runtime::new().unwrap();
        let server = server_runtime.block_on(MockServer::builder().start());
        let responder = SyncResponse {
            fail: Arc::new(AtomicBool::new(false)),
            requests: Arc::new(AtomicUsize::new(0)),
        };
        server_runtime.block_on(
            Mock::given(method("GET"))
                .and(path_regex("^/_matrix/client/[^/]+/sync$"))
                .respond_with(responder.clone())
                .mount(&server),
        );
        let dir = tempfile::TempDir::new().unwrap();
        let session = Session::open(dir.path().into(), Arc::new(Plain), unlock());
        // Retain a lease until the loop has joined. No store close can race
        // the test thread's final SDK drops.
        let lease = session.admit().unwrap();
        let client = lease
            .stores()
            .block_on(crate::abuse::test_client(&server.uri(), &[]));
        *guard(&session.shared.status) = signed_in("@me:example.org", None);
        let shared = session.shared.clone();
        let runtime = lease.stores().runtime().handle().clone();
        let worker = std::thread::spawn(move || {
            run_sync(&shared, client, "@me:example.org".into(), runtime);
        });
        let wait_for = |predicate: &dyn Fn(&ConnectionHealth) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                let snapshot = session.connection_health();
                if predicate(&snapshot) || Instant::now() >= deadline {
                    break snapshot;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let success = wait_for(&|health| health.last_success_at.is_some());
        responder.fail.store(true, Ordering::SeqCst);
        let failure =
            wait_for(&|health| health.consecutive_failures > 0 && health.retry_delay_ms > 0);
        responder.fail.store(false, Ordering::SeqCst);
        let recovery = wait_for(&|health| {
            health.last_success_at != failure.last_success_at && health.last_error.is_none()
        });
        // Close admission, join the complete loop, then allow stores to close.
        assert_eq!(session.lock(Duration::ZERO, || {}).0, StoreState::Locking);
        let joined = worker.join();
        drop(lease);
        let stopped = session.lock(Duration::from_secs(5), || {}).0;
        assert!(
            joined.is_ok(),
            "the production sync loop must exit normally"
        );
        assert_eq!(stopped, StoreState::Locked);
        assert_eq!(success.sync_mode, SyncMode::Classic);
        assert!(success.last_attempt_at.is_some());
        assert!(success.last_success_at.is_some());
        assert_eq!(success.consecutive_failures, 0);
        assert_eq!(failure.sync_mode, SyncMode::Classic);
        assert!(failure.last_attempt_at >= success.last_attempt_at);
        // A request already in flight when failure mode is set can succeed
        // before the first failed request. Its observation must not be lost.
        assert!(failure.last_success_at >= success.last_success_at);
        assert!(failure.consecutive_failures > 0);
        assert_eq!(failure.retry_delay_ms, 1000);
        assert_eq!(failure.last_error, Some(SignInError::SyncFailed));
        assert!(recovery.last_success_at > failure.last_success_at);
        assert_eq!(recovery.consecutive_failures, 0);
        assert_eq!(recovery.retry_delay_ms, 0);
        assert_eq!(recovery.last_error, None);
        assert!(responder.requests.load(Ordering::SeqCst) >= 3);
        assert_eq!(session.connection_health().last_success_at, None);
    }

    #[test]
    /// Keep the last successful observation through failures and clear failure state on recovery.
    fn given_sync_observations_then_success_failure_and_recovery_preserve_actual_history() {
        let mut health = SyncHealth::default();
        assert_eq!(health.mode, SyncMode::Unknown);
        assert_eq!(health.last_success_at, None);
        health.observe(Some(10), SyncMode::Classic, None, Duration::from_secs(1));
        let success = health.last_success_at;
        assert!(success.is_some());
        assert_eq!(health.last_attempt_at, Some(10));
        health.observe(
            Some(20),
            SyncMode::Classic,
            Some(SignInError::SyncFailed),
            Duration::from_secs(2),
        );
        assert_eq!(health.last_success_at, success);
        assert_eq!(health.last_attempt_at, Some(20));
        assert_eq!(health.consecutive_failures, 1);
        assert_eq!(health.retry_delay_ms, 2000);
        assert_eq!(health.last_error, Some(SignInError::SyncFailed));
        health.consecutive_failures = u32::MAX;
        health.observe(
            None,
            SyncMode::Unknown,
            Some(SignInError::SyncFailed),
            Duration::from_secs(1),
        );
        assert_eq!(health.consecutive_failures, u32::MAX);
        assert_eq!(health.last_attempt_at, Some(20));
        health.observe(Some(30), SyncMode::Sliding, None, Duration::from_secs(1));
        assert_eq!(health.mode, SyncMode::Sliding);
        assert_eq!(health.consecutive_failures, 0);
        assert_eq!(health.retry_delay_ms, 0);
        assert_eq!(health.last_error, None);
    }

    /// GIVEN an open session WHEN a ring notification is queued through
    /// `while_open` before, during and after a lock THEN it runs only before:
    /// the lock's `announce`, which clears the UI's notifications, already
    /// sees the new generation, and nothing runs after it.
    #[test]
    fn given_a_lock_then_while_open_runs_only_in_the_open_generation() {
        use crate::calls::ring_events::Env;
        let dir = tempfile::TempDir::new().unwrap();
        let session = Session::open(dir.path().into(), Arc::new(Plain), unlock());
        assert_eq!(settled(&session), StoreState::Protected);
        let shared = session.shared.clone();
        let generation = Env::open_generation(&*shared).unwrap();
        let mut runs = 0;
        shared.while_open(generation, &mut || runs += 1);
        assert_eq!(runs, 1);
        let mut during = 0;
        session.lock(Duration::ZERO, || {
            shared.while_open(generation, &mut || during += 1);
        });
        assert_eq!(during, 0);
        shared.while_open(generation, &mut || runs += 1);
        assert_eq!(runs, 1);
        assert_eq!(Env::open_generation(&*shared), None);
    }

    /// GIVEN an open session WHEN long work asks whether it may go on THEN
    /// it may only in the open generation, not while a sign-out holds new
    /// work back, and not once a lock began.
    #[test]
    fn given_a_hold_or_a_lock_then_long_work_may_not_continue() {
        let dir = tempfile::TempDir::new().unwrap();
        let session = Session::open(dir.path().into(), Arc::new(Plain), unlock());
        assert_eq!(settled(&session), StoreState::Protected);
        let generation = session.open_generation().expect("open");
        assert!(session.may_continue(generation));
        assert!(!session.may_continue(generation + 1));
        assert!(session.hold_new_work(Instant::now() + Duration::from_secs(1)));
        assert!(!session.may_continue(generation));
        session.release_new_work();
        assert!(session.may_continue(generation));
        session.lock(Duration::ZERO, || {});
        assert!(!session.may_continue(generation));
    }

    #[test]
    /// GIVEN long work (a join) holding a lease WHEN a sign-out holds new work
    /// or a lock begins THEN the work may not continue while the hold or the
    /// lock still waits for its lease, so it can stop, and the hold or the
    /// lock ends once that lease drops.
    fn given_long_work_holding_a_lease_then_a_waiting_hold_or_lock_stops_it() {
        let dir = tempfile::TempDir::new().unwrap();
        let session = Session::open(dir.path().into(), Arc::new(Plain), unlock());
        assert_eq!(settled(&session), StoreState::Protected);
        *guard(&session.shared.status) = signed_in("@alice:s", None);
        let generation = session.open_generation().expect("open");
        // What `Core::join_gone` checks every 100 ms, waiting at most 5 s.
        let stops = || {
            let started = Instant::now();
            while session.may_continue(generation) {
                assert!(
                    started.elapsed() < Duration::from_secs(5),
                    "never told to stop"
                );
                std::thread::yield_now();
            }
        };
        let deadline = || Instant::now() + Duration::from_secs(30);

        let work = session.admit().unwrap();
        let sign_out = session.admit().unwrap();
        std::thread::scope(|scope| {
            let held = scope.spawn(|| session.hold_new_work(deadline()));
            stops();
            assert!(!held.is_finished(), "the hold still waits for the work");
            drop(work);
            assert!(held.join().unwrap(), "the hold ends once the work stopped");
        });
        session.release_new_work();
        drop(sign_out);

        assert!(
            session.may_continue(generation),
            "a released hold admits work again"
        );
        let work = session.admit().unwrap();
        std::thread::scope(|scope| {
            let locked = scope.spawn(|| session.lock(Duration::from_secs(30), || {}));
            stops();
            assert!(!locked.is_finished(), "the lock still waits for the work");
            drop(work);
            assert!(
                locked.join().unwrap().1.is_some(),
                "the stores closed after the drain"
            );
        });
    }

    #[test]
    /// Prevent a sync round from publishing health after its session generation ends.
    fn given_lock_during_sync_then_health_reset_rejects_stale_round_commit() {
        let dir = tempfile::TempDir::new().unwrap();
        let session = Session::open(dir.path().into(), Arc::new(Plain), unlock());
        *guard(&session.shared.status) = signed_in("@alice:s", None);
        let lease = session.admit().unwrap();
        lease
            .commit(|| {
                guard(&session.shared.health).observe(
                    Some(10),
                    SyncMode::Classic,
                    None,
                    Duration::ZERO,
                )
            })
            .unwrap();
        assert!(session.connection_health().last_success_at.is_some());
        assert_eq!(session.lock(Duration::ZERO, || {}).0, StoreState::Locking);
        assert!(
            lease
                .commit(|| guard(&session.shared.health).observe(
                    Some(20),
                    SyncMode::Classic,
                    None,
                    Duration::ZERO
                ))
                .is_err()
        );
        let health = session.connection_health();
        assert_eq!(health.store_state, StoreState::Locking);
        assert_eq!(health.sync_mode, SyncMode::Unknown);
        assert_eq!(health.last_success_at, None);
        assert_eq!(health.last_attempt_at, None);
        drop(lease);
        assert_eq!(
            session.lock(Duration::from_secs(5), || {}).0,
            StoreState::Locked
        );
        assert_eq!(session.unlock(), StoreState::Unlocking);
        assert_eq!(settled(&session), StoreState::Protected);
        assert_eq!(session.connection_health().last_success_at, None);
    }

    /// GIVEN a comparison without its seven emoji WHEN the page confirms THEN
    /// nothing is queued: a match needs something to compare. Declining is
    /// still allowed.
    #[test]
    fn given_a_comparison_without_seven_emoji_then_confirm_is_refused() {
        for count in [0, 6, 8] {
            let mut security = unverified();
            let mut view = flow(VerificationPhase::Compare).unwrap();
            let one = view.emoji[0].clone();
            view.emoji.resize(count, one);
            security.status.verification = Some(view);
            assert!(
                !queue_verification(&mut security, VerifyAction::Confirm("f1".into())),
                "{count} emoji"
            );
            assert!(queue_verification(
                &mut security,
                VerifyAction::Cancel("f1".into())
            ));
        }
    }

    /// GIVEN an unverified device WHEN a start is queued THEN the operation
    /// is working until the security thread has run it, so a second start
    /// (or any other action) is refused meanwhile.
    #[test]
    fn given_a_queued_verification_then_a_second_action_waits() {
        let mut security = unverified();
        assert!(queue_verification(&mut security, VerifyAction::Start));
        assert_eq!(security.status.operation, SecurityOperation::Working);
        assert!(!queue_verification(&mut security, VerifyAction::Start));
        // The thread takes the command; until it publishes, still working.
        security.command = None;
        assert!(!queue_verification(&mut security, VerifyAction::Start));
    }

    /// GIVEN this device's identity state WHEN the page asks to verify a
    /// contact THEN only a verified device queues it, and not while another
    /// flow is open; verifying this device is no longer offered once it is
    /// verified.
    #[test]
    fn given_a_contact_verification_then_only_a_verified_device_queues_it() {
        let contact = || VerifyAction::StartContact("!dm:s".into());
        for identity in [
            IdentityState::Unknown,
            IdentityState::None,
            IdentityState::Unverified,
        ] {
            let mut security = unverified();
            security.status.identity = identity;
            assert!(
                !queue_verification(&mut security, contact()),
                "{identity:?}"
            );
            assert!(security.command.is_none());
        }
        let mut verified = unverified();
        verified.status.identity = IdentityState::Verified;
        assert!(!queue_verification(&mut verified, VerifyAction::Start));
        verified.status.verification = flow(VerificationPhase::Waiting);
        assert!(
            !queue_verification(&mut verified, contact()),
            "a flow is open"
        );
        verified.status.verification = flow(VerificationPhase::Done);
        assert!(queue_verification(&mut verified, contact()));
        assert!(matches!(
            verified.command,
            Some(SecurityCommand::Verify(VerifyAction::StartContact(ref room))) if room == "!dm:s"
        ));
        assert_eq!(verified.status.operation, SecurityOperation::Working);
    }

    /// GIVEN this device's state WHEN it asks to verify a member of a room
    /// THEN only a verified device with no open flow and nothing running
    /// queues it, with the room and member unchanged.
    #[test]
    fn given_a_member_verification_then_only_a_verified_idle_device_queues_it() {
        let member = || {
            VerifyAction::StartMember(
                "!group:s".into(),
                matrix_sdk::ruma::OwnedUserId::try_from("@bob:s").unwrap(),
            )
        };
        for identity in [
            IdentityState::Unknown,
            IdentityState::None,
            IdentityState::Unverified,
        ] {
            let mut security = unverified();
            security.status.identity = identity;
            assert!(!queue_verification(&mut security, member()), "{identity:?}");
            assert!(security.command.is_none());
        }
        let mut verified = unverified();
        verified.status.identity = IdentityState::Verified;
        verified.status.verification = flow(VerificationPhase::Compare);
        assert!(
            !queue_verification(&mut verified, member()),
            "a flow is open"
        );
        verified.status.verification = flow(VerificationPhase::Done);
        verified.status.operation = SecurityOperation::Working;
        assert!(!queue_verification(&mut verified, member()), "busy");
        verified.status.operation = SecurityOperation::Idle;
        assert!(queue_verification(&mut verified, member()));
        assert!(matches!(
            verified.command,
            Some(SecurityCommand::Verify(VerifyAction::StartMember(ref room, ref user)))
                if room == "!group:s" && user.as_str() == "@bob:s"
        ));
        assert_eq!(verified.status.operation, SecurityOperation::Working);
    }

    /// GIVEN this device's state WHEN it asks to verify another of the
    /// account's devices THEN only a verified device with no open flow and
    /// nothing running queues it.
    #[test]
    fn given_a_device_verification_then_only_a_verified_idle_device_queues_it() {
        let device = || VerifyAction::StartDevice("OTHER".into());
        for identity in [
            IdentityState::Unknown,
            IdentityState::None,
            IdentityState::Unverified,
        ] {
            let mut security = unverified();
            security.status.identity = identity;
            assert!(!queue_verification(&mut security, device()), "{identity:?}");
            assert!(security.command.is_none());
        }
        let mut verified = unverified();
        verified.status.identity = IdentityState::Verified;
        verified.status.verification = flow(VerificationPhase::Compare);
        assert!(
            !queue_verification(&mut verified, device()),
            "a flow is open"
        );
        verified.status.verification = flow(VerificationPhase::Cancelled);
        verified.status.operation = SecurityOperation::WaitingForConfirmation;
        assert!(!queue_verification(&mut verified, device()), "busy");
        verified.status.operation = SecurityOperation::Idle;
        assert!(queue_verification(&mut verified, device()));
        assert!(matches!(
            verified.command,
            Some(SecurityCommand::Verify(VerifyAction::StartDevice(ref id))) if id == "OTHER"
        ));
        assert!(
            !queue_verification(&mut verified, device()),
            "a second one waits for the first"
        );
    }

    /// GIVEN each phase WHEN an action arrives THEN only the action for that
    /// flow and phase is queued.
    #[test]
    fn given_each_phase_then_only_its_actions_are_queued() {
        let id = || "f1".to_owned();
        let cases = [
            (
                VerificationPhase::Incoming,
                VerifyAction::Accept(id()),
                true,
            ),
            (
                VerificationPhase::Incoming,
                VerifyAction::Confirm(id()),
                false,
            ),
            (VerificationPhase::Incoming, VerifyAction::Start, false),
            (
                VerificationPhase::Compare,
                VerifyAction::Confirm(id()),
                true,
            ),
            (
                VerificationPhase::Compare,
                VerifyAction::Accept(id()),
                false,
            ),
            (VerificationPhase::Compare, VerifyAction::Cancel(id()), true),
            (
                VerificationPhase::Compare,
                VerifyAction::Cancel("other".into()),
                false,
            ),
            // A confirmation the other side never got must not leave the
            // flow stuck: waiting can be cancelled.
            (
                VerificationPhase::Confirmed,
                VerifyAction::Cancel(id()),
                true,
            ),
            (
                VerificationPhase::Confirmed,
                VerifyAction::Confirm(id()),
                false,
            ),
            (VerificationPhase::Cancelled, VerifyAction::Start, true),
            (
                VerificationPhase::Cancelled,
                VerifyAction::Cancel(id()),
                false,
            ),
        ];
        for (phase, action, expected) in cases {
            let mut security = unverified();
            security.status.verification = flow(phase);
            let label = format!("{phase:?} {action:?}");
            assert_eq!(
                queue_verification(&mut security, action),
                expected,
                "{label}"
            );
        }
    }
    use crate::credentials::{CredentialSource, Credentials, PromptError, SecretPrompt};
    use crate::passphrase::KdfParams;
    use crate::vault::VaultError;
    use persephone_contracts::{SasEmoji, VerificationView};

    /// Keeps the sealed key as it is: enough for a profile in a temporary
    /// folder.
    struct Plain;

    impl KeyProtector for Plain {
        fn protect(&self, data: &[u8]) -> Result<Vec<u8>, VaultError> {
            Ok(data.to_vec())
        }

        fn unprotect(&self, blob: &[u8]) -> Result<Zeroizing<Vec<u8>>, VaultError> {
            Ok(Zeroizing::new(blob.to_vec()))
        }
    }

    /// Answers every passphrase prompt with the same passphrase.
    struct Answer;

    impl CredentialSource for Answer {
        fn ask(&self, _: &str) -> Result<Credentials, PromptError> {
            Err(PromptError::Unsupported)
        }

        fn ask_secret(&self, _: SecretPrompt<'_>) -> Result<Zeroizing<String>, PromptError> {
            Ok(Zeroizing::new("correct horse battery".into()))
        }
    }

    fn unlock() -> Unlock {
        Unlock {
            source: Arc::new(Answer),
            kdf: KdfParams::new(64, 1, 1).unwrap(),
            backoff: Duration::ZERO,
        }
    }

    fn settled(session: &Session) -> StoreState {
        let deadline = Instant::now() + Duration::from_secs(30);
        while session.state() == StoreState::Unlocking && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        session.state()
    }

    /// GIVEN a saved idle lock of five minutes WHEN the profile has no
    /// passphrase THEN the effective idle lock is off, because a lock could
    /// not be reopened with a passphrase; WHEN the passphrase is on THEN it
    /// applies, and WHEN it is turned off again THEN it is off again.
    #[test]
    fn given_a_saved_idle_lock_then_it_applies_only_with_a_passphrase() {
        let dir = tempfile::TempDir::new().unwrap();
        let session = Session::open(dir.path().into(), Arc::new(Plain), unlock());
        session.shared.idle_lock_minutes.store(5, Ordering::SeqCst);
        assert_eq!(session.idle_lock_minutes(), 0, "no passphrase");

        let wait = |session: &Session| {
            let deadline = Instant::now() + Duration::from_secs(30);
            while session.security_status().operation != SecurityOperation::Idle
                && Instant::now() < deadline
            {
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        session.set_profile_passphrase(true, Arc::new(Answer));
        wait(&session);
        assert!(session.security_status().profile_passphrase);
        assert_eq!(session.idle_lock_minutes(), 5, "passphrase on");

        session.set_profile_passphrase(false, Arc::new(Answer));
        wait(&session);
        assert!(!session.security_status().profile_passphrase);
        assert_eq!(session.idle_lock_minutes(), 0, "passphrase off again");
        assert_eq!(
            session.shared.idle_lock_minutes.load(Ordering::SeqCst),
            5,
            "the saved setting is kept"
        );
    }

    fn no_scan(_: &Lease) -> Vec<OwnedRoomId> {
        panic!("this restore does not scan")
    }

    fn rooms(names: &[&str]) -> Restore {
        Restore::new(
            names
                .iter()
                .map(|name| OwnedRoomId::try_from(*name).unwrap()),
        )
    }

    /// GIVEN an open session and a restore of three rooms WHEN the steps run
    /// THEN each room is downloaded in order under a lease of its own, which
    /// is the only one held and ends before the next step.
    #[test]
    fn given_a_restore_then_each_room_has_its_own_lease() {
        let dir = tempfile::TempDir::new().unwrap();
        let session = Session::open(dir.path().into(), Arc::new(Plain), unlock());
        let generation = session.shared.open_generation().expect("open");
        let mut restore = rooms(&["!a:s", "!b:s", "!c:s"]);
        let mut seen = Vec::new();
        while !restore.is_empty() {
            let going_on = restore_step(
                &session.shared,
                generation,
                &mut restore,
                Instant::now(),
                no_scan,
                |lease, room| {
                    assert_eq!(lease.generation(), generation);
                    assert_eq!(lock(&session.shared).active, 1, "one lease, this room's");
                    seen.push(room.to_string());
                    true
                },
            );
            assert!(going_on);
            assert_eq!(lock(&session.shared).active, 0, "the lease ended");
        }
        assert_eq!(seen, ["!a:s", "!b:s", "!c:s"]);
    }

    /// GIVEN a restore started at recovery WHEN its first step runs THEN it
    /// reads the joined rooms under the step's own lease and downloads the
    /// first one; WHEN the next step runs before the scan interval THEN it
    /// does not scan again and downloads the next room.
    #[test]
    fn given_a_started_restore_then_the_step_scans_under_its_lease() {
        let dir = tempfile::TempDir::new().unwrap();
        let session = Session::open(dir.path().into(), Arc::new(Plain), unlock());
        let generation = session.shared.open_generation().expect("open");
        let now = Instant::now();
        let mut restore = Restore::start(now);
        let mut seen = Vec::new();
        assert!(restore_step(
            &session.shared,
            generation,
            &mut restore,
            now,
            |lease| {
                assert_eq!(lease.generation(), generation);
                assert_eq!(lock(&session.shared).active, 1, "the step's lease");
                ["!a:s", "!b:s"]
                    .iter()
                    .map(|name| OwnedRoomId::try_from(*name).unwrap())
                    .collect()
            },
            |_, room| {
                seen.push(room.to_string());
                true
            },
        ));
        assert!(restore_step(
            &session.shared,
            generation,
            &mut restore,
            now,
            no_scan,
            |_, room| {
                seen.push(room.to_string());
                true
            },
        ));
        assert_eq!(seen, ["!a:s", "!b:s"]);
        assert!(!restore.wants_step(now), "nothing left until the next scan");
        assert_eq!(lock(&session.shared).active, 0);
    }

    /// GIVEN a restore WHEN the session is locked, or locked and opened
    /// again (a new generation), before a step THEN the step downloads
    /// nothing, the restore ends and the loop is told to stop.
    #[test]
    fn given_a_lock_or_a_new_session_then_the_restore_stops_before_downloading() {
        let dir = tempfile::TempDir::new().unwrap();
        let session = Session::open(dir.path().into(), Arc::new(Plain), unlock());
        let old = session.shared.open_generation().expect("open");
        assert_eq!(
            session.lock(Duration::from_secs(5), || {}).0,
            StoreState::Locked
        );
        let mut restore = rooms(&["!a:s", "!b:s"]);
        let going_on = restore_step(
            &session.shared,
            old,
            &mut restore,
            Instant::now(),
            no_scan,
            |_, _| panic!("no download after a lock"),
        );
        assert!(!going_on);
        assert!(restore.is_empty());

        assert_eq!(session.unlock(), StoreState::Unlocking);
        assert_eq!(settled(&session), StoreState::Protected);
        let mut restore = rooms(&["!a:s", "!b:s"]);
        let going_on = restore_step(
            &session.shared,
            old,
            &mut restore,
            Instant::now(),
            no_scan,
            |_, _| panic!("no download for the old session"),
        );
        assert!(!going_on, "the new session is not the restore's");
        assert!(restore.is_empty());
        // The unlock publishes `protected` before its own look for a saved
        // account (`restore`), which holds a lease for a moment; wait for it
        // so only a lease of the step would remain.
        let deadline = Instant::now() + Duration::from_secs(5);
        while lock(&session.shared).active != 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(lock(&session.shared).active, 0);
    }

    /// GIVEN a restore WHEN a lock begins while a room downloads THEN that
    /// room's lease ends, the remaining rooms are dropped and the loop is
    /// told to stop.
    #[test]
    fn given_a_lock_during_a_download_then_the_rest_of_the_restore_is_dropped() {
        let dir = tempfile::TempDir::new().unwrap();
        let session = Session::open(dir.path().into(), Arc::new(Plain), unlock());
        let generation = session.shared.open_generation().expect("open");
        let mut restore = rooms(&["!a:s", "!b:s", "!c:s"]);
        let going_on = restore_step(
            &session.shared,
            generation,
            &mut restore,
            Instant::now(),
            no_scan,
            |_, _| {
                session.close_admission(|| {});
                true
            },
        );
        assert!(!going_on);
        assert!(restore.is_empty());
        assert_eq!(lock(&session.shared).active, 0);
        assert_eq!(
            session.lock(Duration::from_secs(5), || {}).0,
            StoreState::Locked
        );
    }

    /// GIVEN every lease in use WHEN a restore step runs THEN it downloads
    /// nothing, keeps the room for the next tick and lets the loop go on.
    #[test]
    fn given_no_free_lease_then_the_room_waits_for_the_next_tick() {
        let dir = tempfile::TempDir::new().unwrap();
        let session = Session::open(dir.path().into(), Arc::new(Plain), unlock());
        let generation = session.shared.open_generation().expect("open");
        let held: Vec<_> = (0..MAX_LEASES)
            .map(|_| session.shared.admit().expect("a lease"))
            .collect();
        let mut restore = rooms(&["!a:s", "!b:s"]);
        let going_on = restore_step(
            &session.shared,
            generation,
            &mut restore,
            Instant::now(),
            no_scan,
            |_, _| panic!("no lease, no download"),
        );
        assert!(going_on);
        assert_eq!(restore.len(), 2);
        drop(held);
        let mut first = None;
        assert!(restore_step(
            &session.shared,
            generation,
            &mut restore,
            Instant::now(),
            no_scan,
            |_, room| {
                first = Some(room.to_string());
                true
            }
        ));
        assert_eq!(first.as_deref(), Some("!a:s"));
        assert_eq!(restore.len(), 1);
    }

    /// GIVEN a write meant for the session before a lock WHEN it arrives
    /// after the lock, or after a later unlock THEN it is refused: no stale
    /// status or command reaches the locked or the new session.
    #[test]
    fn given_a_lock_then_writes_for_the_old_session_are_refused() {
        let dir = tempfile::TempDir::new().unwrap();
        let session = Session::open(dir.path().into(), Arc::new(Plain), unlock());
        let old = session.shared.open_generation().expect("open");
        assert!(
            session
                .shared
                .with_security(old, |security| security.status.identity =
                    IdentityState::None)
                .is_some()
        );
        assert_eq!(
            session.lock(Duration::from_secs(5), || {}).0,
            StoreState::Locked
        );
        let late = session.shared.with_security(old, |security| {
            security.status.operation = SecurityOperation::Working;
            security.command = Some(SecurityCommand::Recover(Zeroizing::new("key".into())));
        });
        assert_eq!(late, None);
        assert_eq!(session.security_status(), SecurityStatus::unknown());
        assert!(guard(&session.shared.security).command.is_none());

        assert_eq!(session.unlock(), StoreState::Unlocking);
        assert_eq!(settled(&session), StoreState::Protected);
        let new = session.shared.open_generation().expect("open again");
        assert_ne!(new, old);
        assert_eq!(
            session.shared.with_security(old, |_| ()),
            None,
            "still the old session"
        );
        assert!(session.shared.with_security(new, |_| ()).is_some());
    }
}
