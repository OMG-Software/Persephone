<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import type { TimelineItem } from '../../crates/contracts/generated/contracts';
  import { loadImage, releaseImage, type ImageView } from './bridge';
  import Icon from './Icon.svelte';
  import ImageCanvas from './ImageCanvas.svelte';
  import ImageViewer from './ImageViewer.svelte';
  import { canRetryLoad, declaredText, loadErrorText, shownImages } from './image';
  import PersonName from './PersonName.svelte';
  import Reactions from './Reactions.svelte';
  import { avatarColour, initials, isolate, personText, shownName } from './people';
  import { clockTime, fullTime, toDate } from './time';
  import type { ReactionCount } from './timeline';

  type ImageItem = Extract<TimelineItem, { kind: 'image' }>;

  // A received image (ADR-0009). Nothing is fetched until the user chooses
  // "Load image". Every field is the sender's: the name is inert, isolated
  // text, and the declared size and dimensions are shown as text only. Its
  // actions are in the timeline's bar; its reactions show under it.
  let {
    roomId,
    item,
    names = new Map(),
    reactions = [],
    picking = false,
    onreact,
    onunreact,
    onpicked
  }: {
    roomId: string;
    item: ImageItem;
    names?: ReadonlyMap<string, string>;
    // The reactions to the image, the most used first.
    reactions?: ReactionCount[];
    // Whether the quick reactions are open (the bar's React action).
    picking?: boolean;
    // Reacts with a key, or takes back this account's reaction; absent where
    // reacting is not offered.
    onreact?: (key: string) => void;
    onunreact?: (reactionEventId: string) => void;
    // A quick reaction was chosen: the owner closes them.
    onpicked?: () => void;
  } = $props();

  // idle: placeholder. loading: waiting for the core to decode. drawing: the
  // bands are being fetched. shown: drawn, and the core's copy released.
  let phase = $state<'idle' | 'loading' | 'drawing' | 'shown' | 'failed'>('idle');
  let view = $state<ImageView | null>(null);
  let failure = $state<string | null>(null);
  let retry = $state(true);
  // The drawn canvas, and whether the full-size viewer shows a copy of it.
  // The viewer closes when the canvas goes, so it never outlives the image.
  let drawnCanvas = $state<HTMLCanvasElement | null>(null);
  let viewing = $state(false);
  let openButton = $state<HTMLButtonElement | null>(null);
  let loadButton = $state<HTMLButtonElement | null>(null);
  // Set when the item leaves the page; a late reply is then released at once.
  let gone = false;
  let attempt = 0;
  let slot: symbol | null = null;

  const date = $derived(toDate(item.origin_server_ts));
  const name = $derived(item.name === '' ? 'Image' : item.name);
  const declared = $derived(declaredText(item.size, item.width, item.height));
  const label = $derived('Image: ' + isolate(name));
  const openLabel = $derived('Show full size: ' + isolate(name));

  function release(handle: string) {
    // A lock or sign-out already dropped it; nothing else needs doing.
    releaseImage(handle).catch(() => {});
  }

  function fail(reason: unknown) {
    phase = 'failed';
    failure = loadErrorText(reason);
    retry = canRetryLoad(reason);
  }

  async function load() {
    if (phase === 'loading' || phase === 'drawing' || phase === 'shown') return;
    const mine = ++attempt;
    phase = 'loading';
    failure = null;
    try {
      const reply = await loadImage(roomId, item.event_id);
      if (gone || mine !== attempt) {
        release(reply.handle);
        return;
      }
      view = reply;
      phase = 'drawing';
    } catch (reason) {
      if (!gone && mine === attempt) fail(reason);
    }
  }

  function drawn(canvas: HTMLCanvasElement) {
    if (gone || !view) return;
    // The pixels now live in the canvas only.
    release(view.handle);
    drawnCanvas = canvas;
    phase = 'shown';
    slot = shownImages.admit(() => {
      // Another image's load can evict this one while its viewer is open or
      // its image has the focus. Both go, so the focus moves to the "Load
      // image" button that takes their place, not to the page's body.
      const focused = viewing || (openButton !== null && openButton.contains(document.activeElement));
      if (focused) void tick().then(() => loadButton?.focus());
      slot = null;
      viewing = false;
      drawnCanvas = null;
      view = null;
      phase = 'idle';
    });
  }

  function drawFailed(reason: unknown) {
    if (view) release(view.handle);
    view = null;
    fail(reason);
  }

  onDestroy(() => {
    gone = true;
    if (slot) shownImages.forget(slot);
    if (view && phase === 'drawing') release(view.handle);
  });
</script>

<article class="message" aria-label={'Image from ' + personText(item.sender, names)}>
  <span class="avatar {avatarColour(item.sender)}" aria-hidden="true">{initials(item.sender)}</span>
  <div class="message-body">
    <div class="message-head">
      <strong class="sender"><PersonName userId={item.sender} name={shownName(item.sender, names)} /></strong>
      {#if date}
        <time datetime={date.toISOString()} title={fullTime(date)}>{clockTime(date)}</time>
      {/if}
    </div>
    {#if view && (phase === 'drawing' || phase === 'shown')}
      <div class="image-frame" hidden={phase !== 'shown'}>
        <button
          type="button"
          class="image-open"
          aria-label={openLabel}
          bind:this={openButton}
          disabled={phase !== 'shown'}
          onclick={() => (viewing = true)}
        >
          {#key view.handle}
            <ImageCanvas {view} {label} ondone={drawn} onerror={drawFailed} />
          {/key}
        </button>
      </div>
    {/if}
    {#if phase !== 'shown'}
      <div class="attachment">
        <span class="file-tile" aria-hidden="true"><Icon name="image" /></span>
        <div class="attachment-text">
          <p class="attachment-name"><bdi>{name}</bdi></p>
          <p class="attachment-meta">
            {#if declared}{declared} ·{/if}
            {#if item.encrypted}
              <span class="file-enc"><Icon name="lock" />Encrypted</span>
            {:else}
              <span class="file-plain">Not encrypted</span>
            {/if}
          </p>
        </div>
        {#if phase === 'loading' || phase === 'drawing'}
          <p class="note" role="status">Loading image…</p>
        {:else if phase === 'idle' || retry}
          <button type="button" class="secondary" bind:this={loadButton} onclick={load}>
            {phase === 'failed' ? 'Try again' : 'Load image'}<span class="visually-hidden">: <bdi>{name}</bdi></span>
          </button>
        {/if}
      </div>
      {#if failure}
        <p class="error" role="alert">{failure}</p>
      {/if}
    {/if}
    <Reactions {reactions} {picking} {onreact} {onunreact} {onpicked} />
  </div>
</article>
{#if viewing && drawnCanvas && phase === 'shown'}
  <ImageViewer source={drawnCanvas} {name} onclose={() => (viewing = false)} />
{/if}
