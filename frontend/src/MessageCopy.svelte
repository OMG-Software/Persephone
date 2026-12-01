<script lang="ts">
  import type { TextBlock } from '../../crates/contracts/generated/contracts';
  import { copyPng, copyText } from './clipboard.ts';
  import { messageText } from './copyText.ts';
  import IconAction from './IconAction.svelte';
  import { messagePng } from './messageImage.ts';
  import {
    announcementFor,
    copyMessageImage,
    copyMessageText,
    feedbackFor,
    iconFor,
    labelFor,
    type CopyKind,
    type CopyResult,
    type Feedback
  } from './messageCopy.ts';

  // Three buttons that copy one text message: its text, its Markdown and an
  // image of it. A copy shows its result on the clicked button; a failure
  // also shows a message under the bar. A screen reader hears a success
  // from the status region, which stays in place so its change is announced,
  // and a failure from the alert.
  let {
    sender,
    body,
    formatted = null,
    element,
    blocked = true
  }: {
    // Untrusted: rendered as isolated text only.
    sender: string;
    body: string;
    formatted?: TextBlock[] | null;
    // The message's element, which the image is painted from.
    element: HTMLElement | null;
    // Screen capture is blocked in Settings: no image is made.
    blocked?: boolean;
  } = $props();

  let feedback = $state<Feedback | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  // The number of the newest click. Only its copy shows a result, and no
  // result shows after the bar is gone.
  let latest = 0;

  // Clears the shown result and numbers this click.
  function start(): number {
    clearTimeout(timer);
    feedback = null;
    latest += 1;
    return latest;
  }

  function show(click: number, kind: CopyKind, result: CopyResult): void {
    if (click !== latest) return;
    const next = feedbackFor(kind, result);
    feedback = next;
    timer = setTimeout(() => (feedback = null), next.ms);
  }

  // Each handler starts its copy in the click's own turn, with no await
  // before it.
  function text(): void {
    const click = start();
    void copyMessageText(messageText(body, formatted), copyText).then((r) => show(click, 'text', r));
  }

  function markdown(): void {
    const click = start();
    void copyMessageText(body, copyText).then((r) => show(click, 'markdown', r));
  }

  function image(): void {
    const click = start();
    void copyMessageImage({ blocked, element, paint: messagePng, write: copyPng }).then((r) =>
      show(click, 'image', r)
    );
  }

  $effect(() => () => {
    latest += 1;
    clearTimeout(timer);
  });
</script>

<div
  class="message-copy"
  class:showing={feedback !== null}
  role="group"
  aria-label="Copy message"
  data-capture="skip"
>
  <span class="copy-buttons">
    <IconAction
      icon={iconFor('text', feedback)}
      label={labelFor('text', feedback)}
      name="Copy text"
      onclick={text}>from <bdi>{sender}</bdi></IconAction
    >
    <IconAction
      icon={iconFor('markdown', feedback)}
      label={labelFor('markdown', feedback)}
      name="Copy as Markdown"
      onclick={markdown}>from <bdi>{sender}</bdi></IconAction
    >
    <IconAction
      icon={iconFor('image', feedback)}
      label={labelFor('image', feedback)}
      name="Copy as image"
      onclick={image}>from <bdi>{sender}</bdi></IconAction
    >
  </span>
  <p class="visually-hidden" role="status">{announcementFor(feedback)}</p>
  {#if feedback?.message}
    <p class="copy-error" role="alert">{feedback.message}</p>
  {/if}
</div>
