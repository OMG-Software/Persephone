<script lang="ts">
  import { onDestroy, onMount, untrack } from 'svelte';
  import type { CallParticipantLevel, CallStatus } from '../../crates/contracts/generated/contracts';
  import {
    callMicrophone,
    callStatus,
    callVolume,
    callWindowReady,
    closeCallWindow,
    setCallFullscreen,
    watchSession
  } from './bridge';
  import { CallSliders } from './callSliders';
  import { FullscreenReporter } from './fullscreen';
  import { IDLE_CALL, inCall, levelMap } from './calls';
  import { RETURN_TO_MAIN_LABEL, SelfClose } from './callWindow';
  import CallView from './CallView.svelte';
  import Icon from './Icon.svelte';

  // The call window (ADR-0060): the call view as a window of its own, which
  // the main window pops out. It may call only the call commands; it has no
  // rooms, names or keys. Closing it puts the call back in the main window,
  // and the call goes on. `initialStatus` is what shows before the first
  // status read; the page mounts with none, so it starts idle.
  let { initialStatus = IDLE_CALL }: { initialStatus?: CallStatus } = $props();
  let status = $state<CallStatus>(untrack(() => initialStatus));
  let ownLevel = $state(0);
  let levels = $state<ReadonlyMap<string, number>>(new Map());
  let ticks = $state(0);
  let unreachable = $state<string | null>(null);
  // Numbers the status reads, so an older answer never replaces a newer one.
  let request = 0;
  // The window closes itself after a call it saw ends, unless it is
  // brought to the front in that time.
  const selfClose = new SelfClose(close);

  function close() {
    void closeCallWindow().catch(() => {});
  }

  function take(next: CallStatus) {
    status = next;
    selfClose.status(inCall(next), next.phase === 'ended');
    if (next.phase !== 'active') {
      ownLevel = 0;
      levels = new Map();
    }
  }

  async function refresh() {
    const mine = ++request;
    try {
      const next = await callStatus();
      if (mine === request) take(next);
    } catch {
      // The window keeps what it shows; the next change reads again.
    }
  }

  // Runs one command of the view and shows its reply, unless a newer read
  // or command has started since.
  async function run(command: () => Promise<CallStatus>) {
    const mine = ++request;
    const next = await command();
    if (mine === request) take(next);
  }

  // The view's volume and gain sends, for the window's life (callSliders.ts).
  // The gain goes with the call's own automatic level flag and noise
  // suppression choice (ADR-0074), read from the newest status when it is
  // sent.
  const sliders = new CallSliders(
    (percent) => run(() => callVolume(percent)),
    (gain) => run(() => callMicrophone(status.autoLevel, gain, status.strongNoise))
  );

  // The host turns the window full screen on Windows; Escape, the exit
  // button and the end of the share all come here and send false.
  onMount(() => {
    const reporter = new FullscreenReporter(document, setCallFullscreen);
    const report = () => reporter.report();
    document.addEventListener('fullscreenchange', report);
    return () => document.removeEventListener('fullscreenchange', report);
  });

  // The first status read: when it works, the page can show and run the
  // call, so it tells the host it is ready (ADR-0060). A failure leaves it
  // unready, and the main window then keeps the call itself.
  async function start() {
    const mine = ++request;
    const next = await callStatus();
    if (mine === request) take(next);
    await callWindowReady();
  }

  function takeLevels(next: CallParticipantLevel[]) {
    levels = status.phase === 'active' ? levelMap(next) : new Map();
  }

  // The window outlives a session change. Nothing the old session's sliders
  // still wait to send may reach the next one, so they clear first.
  function sessionChanged() {
    sliders.clear();
    void refresh();
  }

  onMount(() => {
    const nothing = () => {};
    void watchSession(
      sessionChanged,
      nothing,
      nothing,
      nothing,
      refresh,
      () => (ticks += 1),
      nothing,
      nothing,
      (level) => (ownLevel = status.phase === 'active' ? level : 0),
      takeLevels
    )
      .then(start)
      .catch(() => (unreachable = 'The call window could not reach Persephone.'));
  });

  onDestroy(() => selfClose.stop());
</script>

<svelte:window onfocus={() => selfClose.shown()} />

<main class="call-page">
  <CallView {status} {ownLevel} {levels} {ticks} {run} {sliders} notice={unreachable} onclose={close}>
    {#snippet headerAction()}
      <!-- Closing the window puts the call back in the main window. With no
           call, the view's own Close does the same. -->
      {#if inCall(status)}
        <button type="button" class="secondary call-return" onclick={close}>
          <Icon name="pop-in" />
          {RETURN_TO_MAIN_LABEL}
        </button>
      {/if}
    {/snippet}
  </CallView>
</main>
