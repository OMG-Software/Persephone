//! When this account is notified, and the desktop notifications it shows
//! (ADR-0022).
//!
//! * **The level** is the account's standard push rules on the homeserver,
//!   so every client and push gateway follows it. "Nothing" turns on the
//!   master rule (`.m.rule.master`). "All", "one-to-one" and "mentions" turn
//!   it off and set the four default room rules (one-to-one or group,
//!   encrypted or not) to notify for every message, or not at all, leaving
//!   the mention and keyword rules as they are. "One-to-one" (ADR-0073)
//!   notifies for every message in the two one-to-one rules and not at all
//!   in the two group rules. Rules for single rooms are left alone. Any
//!   other mix of default rules another client set reads as `custom`.
//! * **A desktop notification** is offered for an event the SDK's push-rule
//!   evaluation says notifies, during sync. Only the room's name and the
//!   sender's name leave this module, projected like any name; never the
//!   message text or its type. The account's own events and events older
//!   than [`RECENT`] (the backlog a first sync after unlocking brings) are
//!   skipped. Whether notifications are on is the session's to check.

use crate::{contacts, views::project_name};
use matrix_sdk::{
    Client, Room,
    deserialized_responses::RawAnySyncOrStrippedTimelineEvent,
    notification_settings::{IsEncrypted, IsOneToOne, RoomNotificationMode},
    ruma::{
        MilliSecondsSinceUnixEpoch, OwnedUserId, UserId,
        push::{PredefinedOverrideRuleId, RuleKind},
    },
    sync::Notification,
};
use persephone_contracts::NotificationLevel;
use persephone_core_protocol::{ErrorCode, MAX_NOTIFICATION_NAME_BYTES};
use std::time::Duration;

/// Events older than this are not shown as desktop notifications.
pub const RECENT: Duration = Duration::from_secs(120);

/// What the UI does for one notification, from the account's settings
/// (ADR-0022, ADR-0073).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Alert {
    /// Show a desktop notification.
    pub toast: bool,
    /// The room's and sender's names may leave the core. Only with `toast`.
    pub names: bool,
    /// Ask for attention: flash the taskbar.
    pub flash: bool,
    /// The alert is for a call that started in a room, not a call to this
    /// user: the text says "Call started", not "Incoming call".
    pub room: bool,
}

impl Alert {
    /// The alert that the three settings give, or `None` when they give
    /// none, so a notification is not even looked at.
    pub fn of(toast: bool, names: bool, flash: bool) -> Option<Self> {
        (toast || flash).then_some(Self {
            toast,
            names: toast && names,
            flash,
            room: false,
        })
    }
}

/// The settings for a call that starts in a room (room-call notification
/// and ring), read together from the account's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomCallSettings {
    /// `room_call_ring`: keep the ring, so the page shows it and rings.
    pub ring: bool,
    /// `room_call_toast`: show a desktop notification.
    pub toast: bool,
    /// `notification_names`: the names may leave the core.
    pub names: bool,
    /// `flash_taskbar`.
    pub flash: bool,
}

impl RoomCallSettings {
    /// The alert for a room call: the notification has its own setting and
    /// does not need `desktop_notifications`. The flash follows
    /// `flash_taskbar`. `None` when neither would show.
    pub fn alert(self) -> Option<Alert> {
        Alert::of(self.toast, self.names, self.flash).map(|alert| Alert {
            room: true,
            ..alert
        })
    }
}

/// Whether the user muted `room`. The SDK reads the mode from the push rules
/// it last synced and has no failure path, so there is no unreadable case to
/// close; a room with no rule of its own is not muted.
pub async fn room_muted(client: &Client, room: &matrix_sdk::ruma::RoomId) -> bool {
    client
        .notification_settings()
        .await
        .get_user_defined_room_notification_mode(room)
        .await
        == Some(RoomNotificationMode::Mute)
}

/// The four kinds of room the default rules cover.
const KINDS: [(IsEncrypted, IsOneToOne); 4] = [
    (IsEncrypted::Yes, IsOneToOne::Yes),
    (IsEncrypted::Yes, IsOneToOne::No),
    (IsEncrypted::No, IsOneToOne::Yes),
    (IsEncrypted::No, IsOneToOne::No),
];

/// The default rule's mode for one kind of room at `level`, or `None` for
/// the two levels that set no default rule (`none` and `custom`).
fn mode_of(level: NotificationLevel, one_to_one: IsOneToOne) -> Option<RoomNotificationMode> {
    match (level, one_to_one) {
        (NotificationLevel::All, _) | (NotificationLevel::OneToOne, IsOneToOne::Yes) => {
            Some(RoomNotificationMode::AllMessages)
        }
        (NotificationLevel::Mentions, _) | (NotificationLevel::OneToOne, IsOneToOne::No) => {
            Some(RoomNotificationMode::MentionsAndKeywordsOnly)
        }
        (NotificationLevel::None | NotificationLevel::Custom, _) => None,
    }
}

/// The level the master switch and the four default modes give, in the
/// order of [`KINDS`].
pub fn level_of(master: bool, modes: &[RoomNotificationMode; 4]) -> NotificationLevel {
    if master {
        return NotificationLevel::None;
    }
    [
        NotificationLevel::All,
        NotificationLevel::OneToOne,
        NotificationLevel::Mentions,
    ]
    .into_iter()
    .find(|level| {
        KINDS
            .iter()
            .zip(modes)
            .all(|((_, one_to_one), mode)| mode_of(*level, *one_to_one) == Some(*mode))
    })
    .unwrap_or(NotificationLevel::Custom)
}

/// This account's level, from the push rules the client last synced.
pub async fn level(client: &Client) -> Result<NotificationLevel, ErrorCode> {
    let settings = client.notification_settings().await;
    let master = settings
        .is_push_rule_enabled(RuleKind::Override, PredefinedOverrideRuleId::Master)
        .await
        // A rule set without the master rule cannot be switched off by it.
        .unwrap_or(false);
    let mut modes = [RoomNotificationMode::Mute; 4];
    for ((encrypted, one_to_one), mode) in KINDS.into_iter().zip(&mut modes) {
        *mode = settings
            .get_default_room_notification_mode(encrypted, one_to_one)
            .await;
    }
    Ok(level_of(master, &modes))
}

/// Sets this account's level; `custom` is `invalid_argument`. The SDK does
/// not say whether the homeserver refused or did not answer: `unavailable`.
pub async fn set_level(client: &Client, level: NotificationLevel) -> Result<(), ErrorCode> {
    if level == NotificationLevel::Custom {
        return Err(ErrorCode::InvalidArgument);
    }
    let settings = client.notification_settings().await;
    let master = level == NotificationLevel::None;
    settings
        .set_push_rule_enabled(RuleKind::Override, PredefinedOverrideRuleId::Master, master)
        .await
        .map_err(|_| ErrorCode::Unavailable)?;
    if master {
        // The defaults stay as they were, so turning notifications back on
        // restores them.
        return Ok(());
    }
    for (encrypted, one_to_one) in KINDS {
        // Every level but `none` and `custom` has a mode for each kind.
        let Some(mode) = mode_of(level, one_to_one) else {
            return Err(ErrorCode::InvalidArgument);
        };
        settings
            .set_default_room_notification_mode(encrypted, one_to_one, mode)
            .await
            .map_err(|_| ErrorCode::Unavailable)?;
    }
    Ok(())
}

/// Cuts a projected name to the event's limit on a character boundary.
fn bounded(mut name: String) -> String {
    if name.len() > MAX_NOTIFICATION_NAME_BYTES {
        let mut end = MAX_NOTIFICATION_NAME_BYTES;
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name.truncate(end);
    }
    name
}

/// Whether an event sent at `sent` is recent at `now`: not older than
/// [`RECENT`]. A time in the future counts as recent.
pub fn recent(sent: MilliSecondsSinceUnixEpoch, now: MilliSecondsSinceUnixEpoch) -> bool {
    let (sent, now) = (u64::from(sent.get()), u64::from(now.get()));
    now.saturating_sub(sent) <= RECENT.as_millis() as u64
}

/// The room and sender names to show for `notification`, or `None` when it
/// is not shown: the account's own event, an invitation, an old event, or
/// one without a sender. Ignore state is read locally; an ignored sender or
/// unreadable ignore state suppresses the notification.
pub async fn shown(
    notification: &Notification,
    room: &Room,
    client: &Client,
) -> Option<(String, String)> {
    let RawAnySyncOrStrippedTimelineEvent::Sync(event) = &notification.event else {
        return None;
    };
    // A call ring raises its own notification (ADR-0052); a push rule for it
    // must not raise a second one.
    if event
        .get_field::<String>("type")
        .ok()?
        .is_some_and(|kind| kind == crate::calls::rings::NOTIFICATION_TYPE)
    {
        return None;
    }
    let sender: OwnedUserId = event.get_field("sender").ok()??;
    // State events still flow through sync, but ignored senders never toast.
    if crate::abuse::ignored_set(client)
        .await
        .ok()?
        .contains(&sender)
    {
        return None;
    }
    if client.user_id() == Some(&*sender) {
        return None;
    }
    let sent: MilliSecondsSinceUnixEpoch = event.get_field("origin_server_ts").ok()??;
    if !recent(sent, MilliSecondsSinceUnixEpoch::now()) {
        return None;
    }
    Some(names(client, room, &sender).await)
}

/// The projected, bounded room and sender names of a notification (also
/// used for a call ring, ADR-0052).
pub async fn names(client: &Client, room: &Room, sender: &UserId) -> (String, String) {
    let contact = contacts::contact_of(client, room);
    let room_name = match (room.name(), &contact) {
        (None, Some(contact)) => contacts::shown(contact),
        _ => room
            .cached_display_name()
            .map(|name| project_name(&name.to_string()))
            .unwrap_or_else(|| "A room".to_owned()),
    };
    let sender_name = match room.get_member_no_sync(sender).await {
        Ok(Some(member)) => member
            .display_name()
            .map(project_name)
            .unwrap_or_else(|| contacts::shown(sender)),
        _ => contacts::shown(sender),
    };
    (bounded(room_name), bounded(sender_name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use matrix_sdk::ruma::UInt;

    /// GIVEN the master switch and the default modes WHEN read THEN the
    /// switch wins, matching modes give their level, and a mix is custom.
    #[test]
    fn given_push_rules_then_the_level_follows_them() {
        use RoomNotificationMode::{AllMessages, MentionsAndKeywordsOnly, Mute};
        assert_eq!(level_of(true, &[AllMessages; 4]), NotificationLevel::None);
        assert_eq!(level_of(false, &[AllMessages; 4]), NotificationLevel::All);
        assert_eq!(
            level_of(false, &[MentionsAndKeywordsOnly; 4]),
            NotificationLevel::Mentions
        );
        // All in one-to-one rooms, mentions in groups (ADR-0073), in the
        // order of `KINDS`: encrypted one-to-one, encrypted group, then the
        // same unencrypted.
        let one_to_one = [
            AllMessages,
            MentionsAndKeywordsOnly,
            AllMessages,
            MentionsAndKeywordsOnly,
        ];
        assert_eq!(level_of(false, &one_to_one), NotificationLevel::OneToOne);
        assert_eq!(level_of(true, &one_to_one), NotificationLevel::None);
        // The reverse, a single kind changed, and muted rooms are custom.
        for mix in [
            [
                MentionsAndKeywordsOnly,
                AllMessages,
                MentionsAndKeywordsOnly,
                AllMessages,
            ],
            [
                AllMessages,
                MentionsAndKeywordsOnly,
                MentionsAndKeywordsOnly,
                MentionsAndKeywordsOnly,
            ],
            [Mute; 4],
        ] {
            assert_eq!(level_of(false, &mix), NotificationLevel::Custom);
        }
    }

    /// GIVEN each level that can be set WHEN its modes are read back THEN
    /// they give the same level, so a set level never reads as `custom`.
    #[test]
    fn given_a_set_level_then_its_modes_read_back_as_that_level() {
        for level in [
            NotificationLevel::All,
            NotificationLevel::OneToOne,
            NotificationLevel::Mentions,
        ] {
            let modes = KINDS.map(|(_, one_to_one)| mode_of(level, one_to_one).expect("a mode"));
            assert_eq!(level_of(false, &modes), level);
        }
        for level in [NotificationLevel::None, NotificationLevel::Custom] {
            assert_eq!(mode_of(level, IsOneToOne::Yes), None);
            assert_eq!(mode_of(level, IsOneToOne::No), None);
        }
    }

    /// GIVEN the desktop notification, names and flash settings WHEN
    /// combined THEN there is no alert with both off, and names never leave
    /// the core without a desktop notification (ADR-0073).
    #[test]
    fn given_the_alert_settings_then_names_go_only_with_a_toast() {
        for names in [false, true] {
            assert_eq!(Alert::of(false, names, false), None);
            assert_eq!(
                Alert::of(false, names, true),
                Some(Alert {
                    toast: false,
                    names: false,
                    flash: true,
                    room: false
                })
            );
            for flash in [false, true] {
                assert_eq!(
                    Alert::of(true, names, flash),
                    Some(Alert {
                        toast: true,
                        names,
                        flash,
                        room: false
                    })
                );
            }
        }
    }

    /// GIVEN the room call settings WHEN the alert is made THEN it is a room
    /// alert that does not depend on `desktop_notifications`, names go only
    /// with the toast, and the flash follows its own setting.
    #[test]
    fn given_the_room_call_settings_then_the_alert_is_a_room_alert() {
        let settings = |toast, names, flash| RoomCallSettings {
            ring: true,
            toast,
            names,
            flash,
        };
        assert_eq!(settings(false, true, false).alert(), None);
        assert_eq!(
            settings(true, true, false).alert(),
            Some(Alert {
                toast: true,
                names: true,
                flash: false,
                room: true
            })
        );
        assert_eq!(
            settings(false, true, true).alert(),
            Some(Alert {
                toast: false,
                names: false,
                flash: true,
                room: true
            })
        );
        assert!(!settings(true, false, true).alert().unwrap().names);
    }

    /// GIVEN event times WHEN checked THEN only events at most two minutes
    /// old are recent; a clock ahead of this one still counts.
    #[test]
    fn given_event_times_then_only_recent_ones_notify() {
        let at = |millis: u32| MilliSecondsSinceUnixEpoch(UInt::from(millis));
        let now = at(1_000_000);
        assert!(recent(at(1_000_000), now));
        assert!(recent(at(1_000_000 - 120_000), now));
        assert!(!recent(at(1_000_000 - 120_001), now));
        assert!(recent(at(2_000_000), now));
    }

    /// GIVEN a long name WHEN bounded THEN it is cut on a character
    /// boundary within the limit.
    #[test]
    fn given_a_long_name_then_it_is_cut_on_a_character_boundary() {
        let name = "é".repeat(MAX_NOTIFICATION_NAME_BYTES);
        let cut = bounded(name);
        assert!(cut.len() <= MAX_NOTIFICATION_NAME_BYTES);
        assert!(cut.chars().all(|c| c == 'é'));
        assert_eq!(bounded("Plans".into()), "Plans");
    }
}
