//! History restored from key backup, read under the trust requirement the
//! core uses (`TrustRequirement::CrossSignedOrLegacy`, `account.rs`).
//!
//! A room key restored from backup is marked as a legacy session, which this
//! requirement accepts. When a `/keys/query` answer later brings the sender's
//! device, the SDK recomputes the sender data of that device's sessions
//! (`update_sender_data_from_device_changes`). For a restored session
//! `Device::is_owner_of_session` is always false, so the new value is
//! `UnknownDevice { legacy_session: false, owner_check_failed: true }`.
//! matrix-sdk-crypto 0.19.1 stored it, and the requirement refused the session
//! from then on: on a new device, restored history disappeared as soon as the
//! senders' devices were fetched, while new messages, whose keys arrive over
//! Olm, still showed. From 0.20.0 the SDK keeps the old sender data unless the
//! new one is more trusted. This test guards that.
//!
//! The test uses only the SDK's public API and in-memory stores; it starts no
//! server.

use matrix_sdk::ruma::{
    DeviceId, OwnedDeviceId, OwnedRoomId, OwnedUserId, RoomId, UserId, api::client::keys::get_keys,
    encryption::DeviceKeys, events::AnyMessageLikeEventContent, serde::Raw,
};
use matrix_sdk_crypto::{
    DecryptionSettings, EncryptionSettings, OlmMachine, TrustRequirement,
    types::{events::room::encrypted::EncryptedEvent, requests::AnyOutgoingRequest},
};
use serde_json::{json, value::to_raw_value};
use std::collections::BTreeMap;

fn user(id: &str) -> OwnedUserId {
    UserId::parse(id).unwrap()
}

fn device(id: &str) -> OwnedDeviceId {
    OwnedDeviceId::from(id)
}

/// The trust requirement of the core's client (`account.rs`).
fn core_settings() -> DecryptionSettings {
    DecryptionSettings {
        sender_device_trust_requirement: TrustRequirement::CrossSignedOrLegacy,
    }
}

/// The signed device keys that `machine` uploads with its first
/// `/keys/upload`, as a `/keys/query` answer would carry them.
async fn uploaded_device_keys(machine: &OlmMachine) -> Raw<DeviceKeys> {
    machine
        .outgoing_requests()
        .await
        .unwrap()
        .into_iter()
        .find_map(|request| match request.request() {
            AnyOutgoingRequest::KeysUpload(upload) => upload.device_keys.clone(),
            _ => None,
        })
        .expect("a new machine uploads its device keys")
}

/// Gives `reader` a `/keys/query` answer that holds `keys`, the one device of
/// `owner`, as the sync loop would after the owner became tracked.
async fn answer_keys_query(
    reader: &OlmMachine,
    owner: &UserId,
    owner_device: &DeviceId,
    keys: Raw<DeviceKeys>,
) {
    reader.update_tracked_users([owner]).await.unwrap();
    let query = reader
        .outgoing_requests()
        .await
        .unwrap()
        .into_iter()
        .find(|request| matches!(request.request(), AnyOutgoingRequest::KeysQuery(_)))
        .expect("a tracked user is queried");
    let mut answer = get_keys::v3::Response::new();
    answer.device_keys.insert(
        owner.to_owned(),
        BTreeMap::from([(owner_device.to_owned(), keys)]),
    );
    reader
        .mark_request_as_sent(query.request_id(), &answer)
        .await
        .unwrap();
}

/// A room message from `sender`, encrypted with the sender's current room key.
async fn encrypted_message(
    sender: &OlmMachine,
    sender_id: &UserId,
    room: &RoomId,
) -> Raw<EncryptedEvent> {
    // No recipients: the room key is created and kept by the sender only,
    // as for a message sent before the reader's device existed.
    sender
        .share_room_key(room, std::iter::empty(), EncryptionSettings::default())
        .await
        .unwrap();
    let content: Raw<AnyMessageLikeEventContent> = Raw::from_json(
        to_raw_value(&json!({ "msgtype": "m.text", "body": "sent before the new device" }))
            .unwrap(),
    );
    let encrypted = sender
        .encrypt_room_event_raw(room, "m.room.message", &content)
        .await
        .unwrap();
    Raw::from_json(
        to_raw_value(&json!({
            "type": "m.room.encrypted",
            "event_id": "$history:example.org",
            "sender": sender_id,
            "origin_server_ts": 1_u64,
            "room_id": room,
            "content": encrypted.content,
        }))
        .unwrap(),
    )
}

/// GIVEN a room key that a new device restored from key backup, and a
/// message sent with it before that device existed
/// WHEN the new device then fetches the sender's device keys
/// THEN the message still decrypts under the core's trust requirement, as it
/// did before the fetch.
///
/// With matrix-sdk-crypto 0.19.1 the second decryption failed with
/// `SenderIdentityNotTrusted(None(InsecureSource))`, whose text is "The
/// sending device is not known".
#[tokio::test]
async fn given_a_room_key_restored_from_backup_when_the_senders_device_is_fetched_then_its_history_still_decrypts()
 {
    let room: OwnedRoomId = RoomId::parse("!history:example.org").unwrap();
    let (alice_id, alice_device) = (user("@alice:example.org"), device("ALICEDEVICE"));
    let (bob_id, bob_device) = (user("@bob:example.org"), device("BOBNEWDEVICE"));
    let alice = OlmMachine::new(&alice_id, &alice_device).await;
    let bob = OlmMachine::new(&bob_id, &bob_device).await;
    let alice_keys = uploaded_device_keys(&alice).await;

    let message = encrypted_message(&alice, &alice_id, &room).await;

    // The room key as the key backup holds it, restored on Bob's new device.
    let backed_up = alice
        .store()
        .export_room_keys(|session| session.room_id() == &*room)
        .await
        .unwrap();
    assert_eq!(backed_up.len(), 1, "Alice holds one room key for the room");
    let restored = bob
        .store()
        .import_room_keys(backed_up, Some("1"), |_, _| {})
        .await
        .unwrap();
    assert_eq!(restored.imported_count, 1, "Bob restores the room key");

    let before = bob
        .decrypt_room_event(&message, &room, &core_settings())
        .await;
    assert!(
        before.is_ok(),
        "a restored room key is a legacy session, which the requirement accepts: {:?}",
        before.err()
    );

    answer_keys_query(&bob, &alice_id, &alice_device, alice_keys).await;

    let after = bob
        .decrypt_room_event(&message, &room, &core_settings())
        .await;
    assert!(
        after.is_ok(),
        "restored history stopped decrypting once the sender's device was fetched: {:?}",
        after.err()
    );
}
