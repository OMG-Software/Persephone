<script lang="ts">
  import { onMount } from 'svelte';
  import { notificationLevel, setNotificationLevel, type AccountSettings, type NotificationLevel } from './bridge';
  import { notificationLevelText } from './accountChanges';
  import ProxySettings from './ProxySettings.svelte';
  import { notWindows } from './image';
  import { EVENT_SWITCHES } from './stateText';
  import { OTHER_SWITCHES } from './eventText';
  import {
    CHAT_TEXT_SIZES,
    IDLE_LOCK_CHOICES,
    INTERFACE_TEXT_SIZES,
    idleLockText,
    type SettingsPatch
  } from './preferences';
  import { DEFAULT_THEME, DESIGNS, MODES, designOf, modeOf, themeFor } from './themes.ts';
  import { PRESENCE_CHOICES, PRESENCE_REFUSED, presenceOf } from './presence.ts';

  // This account's preferences. The settings are kept in its encrypted
  // profile through the caller; the notification level is the account's
  // push rules on the homeserver, read and set here.
  let {
    settings,
    failure,
    mac,
    profilePassphrase,
    presenceRefused = false,
    onchange
  }: {
    settings: AccountSettings;
    failure: string | null;
    mac: boolean;
    // The idle lock and the lock shortcut exist only while the profile has a
    // passphrase (ADR-0050). The saved idle time stays as it is.
    profilePassphrase: boolean;
    // The homeserver refused the chosen presence, so it is not shared until
    // the setting changes (issue 86).
    presenceRefused?: boolean;
    // Only the settings a control changes, down to one timeline switch; the
    // caller lays them over the stored ones.
    onchange: (patch: SettingsPatch) => void;
  } = $props();

  // Whether the core cannot read this computer's idle time (ADR-0025).
  const idleUnavailable = notWindows();

  let level = $state<NotificationLevel | null>(null);
  let levelBusy = $state(false);
  let levelFailure = $state<string | null>(null);

  const levelFailures: Record<string, string> = {
    core_unavailable: 'The homeserver could not be reached, or did not take the change.',
    limit_exceeded: 'The notification level is already being changed.',
    locked: 'The session is locked.'
  };

  onMount(async () => {
    try {
      level = (await notificationLevel()).level;
    } catch (reason) {
      levelFailure = levelFailures[String(reason)] ?? 'The notification level could not be read.';
    }
  });

  // The homeserver applies a level once the change is sent; the next sync
  // brings it back, so the choice is shown at once.
  async function chooseLevel(next: Exclude<NotificationLevel, 'custom'>) {
    if (levelBusy || next === level) return;
    levelBusy = true;
    levelFailure = null;
    const previous = level;
    level = next;
    try {
      await setNotificationLevel(next);
    } catch (reason) {
      level = previous;
      levelFailure = levelFailures[String(reason)] ?? 'The notification level could not be changed.';
    } finally {
      levelBusy = false;
    }
  }

  const choices: Exclude<NotificationLevel, 'custom'>[] = ['all', 'one_to_one', 'mentions', 'none'];
</script>

<section class="settings-page" aria-labelledby="preferences-heading">
  <h2 id="preferences-heading">Preferences</h2>
  <p class="lede">
    These settings belong to this account. The notification level is kept on your homeserver, so
    your other apps follow it too; the rest is kept in this computer's encrypted profile.
  </p>
  <div class="panel">
    <h3>Messages</h3>
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.enterSends}
        onchange={(event) => onchange({ enterSends: event.currentTarget.checked })}
      />
      <span>Enter sends the message</span>
    </label>
    <p class="note">
      {settings.enterSends
        ? 'Enter sends. Shift+Enter starts a new line.'
        : `Enter starts a new line. ${mac ? '⌘Enter' : 'Ctrl+Enter'} sends.`}
    </p>
  </div>
  <div class="panel" role="group" aria-labelledby="event-switches-heading">
    <h3 id="event-switches-heading">Room changes in the timeline</h3>
    <p class="note">
      Choose which changes to a room show as lines between the messages. Hiding a kind of change
      hides only its lines; the room itself does not change.
    </p>
    <div class="event-switches">
      {#each EVENT_SWITCHES as { key, label } (key)}
        <label class="switch-row">
          <input
            type="checkbox"
            role="switch"
            checked={settings.timelineEvents[key]}
            onchange={(event) => onchange({ timelineEvents: { [key]: event.currentTarget.checked } })}
          />
          <span>{label}</span>
        </label>
      {/each}
    </div>
  </div>
  <div class="panel" role="group" aria-labelledby="other-switches-heading">
    <h3 id="other-switches-heading">Other events in the timeline</h3>
    <p class="note">
      Choose which other events show as lines between the messages, such as verification
      requests, calls and polls. Persephone shows what kind each event is, not its content.
      Messages of any type, images, files and messages that cannot be decrypted have no switch.
      A deleted message or event shows as a line such as "Message deleted." unless you hide
      those lines below. Invitations by email or phone follow the "Invitations, declined and
      withdrawn" switch above.
    </p>
    <div class="event-switches">
      {#each OTHER_SWITCHES as { key, label } (key)}
        <label class="switch-row">
          <input
            type="checkbox"
            role="switch"
            checked={settings.timelineEvents[key]}
            onchange={(event) => onchange({ timelineEvents: { [key]: event.currentTarget.checked } })}
          />
          <span>{label}</span>
        </label>
      {/each}
    </div>
  </div>
  <div class="panel">
    <h3>Text size</h3>
    <label for="chat-text-size">Message text</label>
    <select
      id="chat-text-size"
      class="field"
      value={settings.chatTextPercent}
      onchange={(event) =>
        onchange({ chatTextPercent: Number(event.currentTarget.value) })}
    >
      {#each CHAT_TEXT_SIZES as size (size)}
        <option value={size}>{size}%{size === 100 ? ' (normal)' : ''}</option>
      {/each}
    </select>
    <label for="interface-text-size">Interface</label>
    <select
      id="interface-text-size"
      class="field"
      value={settings.interfaceTextPercent}
      onchange={(event) =>
        onchange({ interfaceTextPercent: Number(event.currentTarget.value) })}
    >
      {#each INTERFACE_TEXT_SIZES as size (size)}
        <option value={size}>{size}%{size === 100 ? ' (normal)' : ''}</option>
      {/each}
    </select>
    <p class="note">The interface size scales everything else: menus, lists, buttons and settings.</p>
  </div>
  <div class="panel">
    <h3>Theme</h3>
    <fieldset class="choices theme-designs">
      <legend>Design</legend>
      {#each DESIGNS as design (design.value)}
        <label class="choice theme-choice">
          <input
            type="radio"
            name="theme-design"
            value={design.value}
            checked={designOf(settings.theme) === design.value}
            onchange={() => onchange({ theme: themeFor(design.value, modeOf(settings.theme)) })}
          />
          <span class="choice-name"
            >{design.label}{design.value === designOf(DEFAULT_THEME) ? ' (default)' : ''}</span
          >
          <span class="choice-text">{design.description}</span>
        </label>
      {/each}
    </fieldset>
    <fieldset class="choices theme-modes">
      <legend>Mode</legend>
      <div class="theme-mode-row">
        {#each MODES as mode (mode.value)}
          <label class="choice theme-choice">
            <input
              type="radio"
              name="theme-mode"
              value={mode.value}
              checked={modeOf(settings.theme) === mode.value}
              onchange={() => onchange({ theme: themeFor(designOf(settings.theme), mode.value) })}
            />
            <span class="choice-name"
              >{mode.label}{mode.value === modeOf(DEFAULT_THEME) ? ' (default)' : ''}</span
            >
          </label>
        {/each}
      </div>
    </fieldset>
    <p class="note">
      The theme changes at once and belongs to this account; before you sign in or while
      Persephone is locked, the default theme (Knob, dark) shows.
    </p>
  </div>
  <div class="panel">
    <h3>Notifications</h3>
    <fieldset class="choices" disabled={level === null || levelBusy}>
      <legend>Notify me of</legend>
      {#each choices as choice (choice)}
        <label class="switch-row">
          <input
            type="radio"
            name="notification-level"
            value={choice}
            checked={level === choice}
            onchange={() => chooseLevel(choice)}
          />
          <span>{notificationLevelText[choice]}</span>
        </label>
      {/each}
    </fieldset>
    {#if level === 'custom'}
      <p class="note">
        Now: {notificationLevelText.custom}. Choosing a level here sets it for every kind of room.
      </p>
    {:else if level === null && !levelFailure}
      <p class="note" role="status">Reading the notification level…</p>
    {/if}
    <p class="note">
      Rooms with their own setting keep it. Mentions of you still count as mentions. A one-to-one
      chat is a room with two members.
    </p>
    {#if levelFailure}
      <p role="alert" class="error">{levelFailure}</p>
    {/if}
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.desktopNotifications}
        onchange={(event) =>
          onchange({ desktopNotifications: event.currentTarget.checked })}
      />
      <span>Show desktop notifications</span>
    </label>
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.notificationNames}
        disabled={!settings.desktopNotifications && !settings.roomCallToast}
        onchange={(event) => onchange({ notificationNames: event.currentTarget.checked })}
      />
      <span>Show who wrote and in which room</span>
    </label>
    <p class="note">
      {settings.notificationNames
        ? 'A notification shows who wrote and in which room, never the message itself.'
        : 'A notification says only that a message arrived: no names, no message.'} It shows only
      while Persephone's window is not in front. Your system may keep a history of notifications.
    </p>
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.flashTaskbar}
        onchange={(event) => onchange({ flashTaskbar: event.currentTarget.checked })}
      />
      <span>Flash the taskbar</span>
    </label>
    <p class="note">
      While Persephone's window is not in front, its taskbar button flashes for a new message, and
      until you open the window for an incoming call. On macOS the Dock icon bounces instead.
    </p>
  </div>
  <div class="panel">
    <h3>Call sounds</h3>
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.ringSound}
        onchange={(event) => onchange({ ringSound: event.currentTarget.checked })}
      />
      <span>Ring for incoming calls</span>
    </label>
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.callTones}
        onchange={(event) => onchange({ callTones: event.currentTarget.checked })}
      />
      <span>Play a tone when someone joins or leaves the call</span>
    </label>
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.roomCallToast}
        onchange={(event) => onchange({ roomCallToast: event.currentTarget.checked })}
      />
      <span>Show a notification when a call starts in a room</span>
    </label>
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.roomCallRing}
        onchange={(event) => onchange({ roomCallRing: event.currentTarget.checked })}
      />
      <span>Ring when a call starts in a room</span>
    </label>
    <p class="note">
      These sounds play on your system's default speaker, not on the speaker chosen for calls. They
      stay silent while you are deafened.
    </p>
  </div>
  <div class="panel">
    <h3>Connection</h3>
    <ProxySettings />
  </div>
  <div class="panel">
    <h3>Privacy</h3>
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.sendTyping}
        onchange={(event) => onchange({ sendTyping: event.currentTarget.checked })}
      />
      <span>Tell people when you are typing</span>
    </label>
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.sendReadReceipts}
        onchange={(event) => onchange({ sendReadReceipts: event.currentTarget.checked })}
      />
      <span>Show people how far you have read</span>
    </label>
    <p class="note">
      Both are off by default: each tells the homeserver and everyone in the room when you are
      active. You still see other people's. Your other devices always learn what you have read.
    </p>
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.sharePresence}
        onchange={(event) => onchange({ sharePresence: event.currentTarget.checked })}
      />
      <span>Share your presence</span>
    </label>
    <label for="presence">Your presence</label>
    <select
      id="presence"
      class="field"
      value={presenceOf(settings.presence)}
      disabled={!settings.sharePresence}
      onchange={(event) => onchange({ presence: presenceOf(event.currentTarget.value) })}
    >
      {#each PRESENCE_CHOICES as choice (choice.value)}
        <option value={choice.value}>{choice.label}</option>
      {/each}
    </select>
    {#if presenceRefused && settings.sharePresence}
      <p class="note presence-refused" role="status">
        {PRESENCE_REFUSED} Change the setting to try again.
      </p>
    {/if}
    <p class="note">
      On by default: people who share a room with you can see whether you are online. Persephone
      changes your presence at most once a second. When sharing is off, Persephone stops setting
      your presence. Your homeserver may show you offline after a while, and your other signed-in
      apps decide what people see. You still see other people's presence.
    </p>
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.loadRoomPictures}
        onchange={(event) => onchange({ loadRoomPictures: event.currentTarget.checked })}
      />
      <span>Load room pictures automatically</span>
    </label>
    <p class="note">
      Off by default: each room shows its picture only after you choose to load it. Loading a
      picture tells your homeserver, and the server that holds the picture, that you looked at it.
      Persephone decodes pictures in its contained image decoder.
    </p>
    <label class="switch-row">
      <input
        type="checkbox"
        role="switch"
        checked={settings.confirmLinks}
        onchange={(event) => onchange({ confirmLinks: event.currentTarget.checked })}
      />
      <span>Ask before opening links</span>
    </label>
    <p class="note">Shows the full address and asks before your browser opens it.</p>
    {#if profilePassphrase}
      <label for="idle-lock">Lock Persephone when this computer is not used</label>
      <!-- Only Windows reads the computer's idle time yet (ADR-0025); elsewhere
           the setting could not take effect, so it is not offered. -->
      <select
        id="idle-lock"
        class="field"
        disabled={idleUnavailable}
        value={idleUnavailable ? 0 : settings.idleLockMinutes}
        onchange={(event) => onchange({ idleLockMinutes: Number(event.currentTarget.value) })}
      >
        {#each IDLE_LOCK_CHOICES as minutes (minutes)}
          <option value={minutes}>{idleLockText(minutes)}</option>
        {/each}
      </select>
      <p class="note">
        {idleUnavailable
          ? 'Not available on this system yet: Persephone cannot read how long it has been idle.'
          : 'Counts time without keyboard or mouse input on this computer, in any program. Locking closes the profile; your passphrase opens it again.'}
        Lock at once with {mac ? '⌘⇧L' : 'Ctrl+Shift+L'}.
      </p>
    {/if}
  </div>
  {#if failure}
    <p role="alert" class="error">{failure}</p>
  {/if}
</section>
