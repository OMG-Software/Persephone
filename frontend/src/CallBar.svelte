<script lang="ts">
  import type { CallStatus } from '../../crates/contracts/generated/contracts';
  import {
    callAnnouncement,
    CAMERA_TEXT,
    DEVICE_CHANGE_TEXT,
    END_TEXT,
    PHASE_TEXT,
    RING_DECLINED_TEXT,
    screenNote,
    showCallBar
  } from './calls';
  import { SHOW_CALL_LABEL, type CallPlace } from './callWindow';
  import Icon from './Icon.svelte';
  import { platformOf } from './modules';

  // The call, across every room. Room names are untrusted text; the core's
  // codes show as fixed texts from calls.ts. The live region stays in the
  // page so that a change in it is announced.
  //
  // The call view holds the call's controls (ADR-0060 and its amendment of
  // 6 December 2026). While it shows in this window (`place` is `here`), the
  // bar shows nothing but the live region. Otherwise it shows the room, the
  // phase, a button that shows the call (`room`: "Show call" opens its room;
  // `window`: "Call window" brings the call window to the front), "Leave",
  // the "Declined" note and the camera, screen share and device change notes,
  // which must be seen while the call view is not. An ended call shows its
  // reason and "Dismiss".
  let {
    status,
    dismissed,
    place,
    opening = false,
    roomName,
    onleave,
    ondismiss,
    onshow = () => {},
    onwindow = () => {}
  }: {
    status: CallStatus;
    dismissed: boolean;
    // Where this window shows the call (callWindow.ts).
    place: CallPlace;
    // An open waits for the call page: the button is off meanwhile.
    opening?: boolean;
    roomName: string;
    onleave: () => void;
    ondismiss: () => void;
    // Opens the call's room, where the call shows.
    onshow?: () => void;
    // Brings the call window to the front (ADR-0060).
    onwindow?: () => void;
  } = $props();

  const shown = $derived(showCallBar(status, dismissed) && place !== 'here');
  const ended = $derived(status.phase === 'ended');
  const cameraText = $derived(CAMERA_TEXT[status.camera]);
  // The macOS refusal names the setting to change, as in the call view.
  const platform = platformOf(typeof navigator !== 'undefined' ? navigator.platform : '');
  const screenText = $derived(screenNote(status.screen, platform));
</script>

<div class="visually-hidden" aria-live="polite" aria-atomic="true">
  {callAnnouncement(status, dismissed)}
</div>
{#if shown}
  <section class="call-bar" aria-label="Call">
    <div class="call-head">
      <Icon name="phone" />
      <p class="call-room"><bdi>{roomName}</bdi></p>
      <p class="call-phase note">{PHASE_TEXT[status.phase]}</p>
      <span class="call-controls">
        {#if ended}
          <button type="button" class="secondary call-dismiss" onclick={ondismiss}>Dismiss</button>
        {:else}
          {#if place === 'window'}
            <button type="button" class="secondary call-window-open" disabled={opening} onclick={onwindow}>
              <Icon name="video" />
              {opening ? 'Opening the call window…' : 'Call window'}
            </button>
          {:else}
            <button type="button" class="secondary call-show" onclick={onshow}>
              <Icon name="video" />
              {SHOW_CALL_LABEL}
            </button>
          {/if}
          <button type="button" class="secondary call-leave" onclick={onleave}>Leave</button>
        {/if}
      </span>
    </div>
    {#if !ended && status.ringDeclined}
      <p class="call-declined note" role="status">{RING_DECLINED_TEXT}</p>
    {/if}
    {#if !ended && cameraText !== ''}
      <p class="call-camera-note note" role="status">{cameraText}</p>
    {/if}
    {#if !ended && screenText !== ''}
      <p class="call-screen-note note" role="status">{screenText}</p>
    {/if}
    {#if !ended && status.deviceChange}
      <p class="call-device-note note" role="status">{DEVICE_CHANGE_TEXT[status.deviceChange]}</p>
    {/if}
    {#if ended}
      <p class="call-end">{status.ended === null ? END_TEXT.internal : END_TEXT[status.ended]}</p>
    {/if}
  </section>
{/if}
