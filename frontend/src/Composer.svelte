<script lang="ts">
  import type {
    PendingMessage,
    RoomEncryption,
    SendFailure
  } from '../../crates/contracts/generated/contracts';
  import EncryptionIcon from './EncryptionIcon.svelte';
  import Icon from './Icon.svelte';
  import ImageDraftView from './ImageDraft.svelte';
  import { pastedImage, type ImageDraft, type PastedImage } from './image';
  import { isolate } from './people';
  import { composerKey } from './preferences';
  import { clockTime, fullTime, toDate } from './time';
  import type { Quote } from './timeline';
  import { byteLength, MAX_DRAFT_BYTES } from './drafts';

  let textarea: HTMLTextAreaElement | undefined;

  /** Move keyboard focus to the text box, with the caret after the draft. A disabled box keeps no focus. */
  export function focus() {
    if (!textarea || textarea.disabled) return;
    textarea.focus();
    const end = textarea.value.length;
    textarea.setSelectionRange(end, end);
  }

  let {
    pending,
    blocked,
    encryption,
    roomName,
    roomId = '',
    draft = $bindable(''),
    draftVersion,
    onsend,
    onretry,
    ondiscard,
    onallow,
    imageDraft = null,
    attaching = false,
    attachingFile = false,
    onattachfile = () => {},
    sendingImage = false,
    imageError = null,
    onattach = () => {},
    onpasteimage,
    onsendimage = () => {},
    oncancelimage = () => {},
    enterSends = true,
    replyingTo = null,
    oncancelreply = () => {},
    editing = false,
    oncanceledit = () => {},
    typing = [],
    typingCut = false,
    ontyping,
    onchange = () => {}
  }: {
    // Messages sent from this device that the timeline does not show yet.
    pending: PendingMessage[];
    // Why sending is not possible here, or null.
    blocked: string | null;
    encryption: RoomEncryption;
    roomName: string;
    roomId?: string;
    // The unsent text. The caller keeps it, so it survives while another
    // screen, such as a verification, replaces the room view.
    draft?: string;
    // Advanced when the draft was sent after a confirmation, to clear it.
    draftVersion: number;
    onsend: (body: string) => Promise<boolean>;
    onretry: (localId: number) => void;
    ondiscard: (localId: number) => void;
    onallow: (localId: number) => void;
    // A picked image waiting for Send or Cancel, and whether the core's file
    // dialog is open or the image is being queued.
    imageDraft?: ImageDraft | null;
    attaching?: boolean;
    // Whether the core's dialog for a file to send is open (ADR-0029).
    attachingFile?: boolean;
    onattachfile?: () => void;
    sendingImage?: boolean;
    // Why the last attach or image send failed, as fixed text.
    imageError?: string | null;
    onattach?: () => void;
    // A paste that holds an image instead of text (ADR-0042); absent where
    // images cannot be attached.
    onpasteimage?: (pasted: PastedImage) => void;
    onsendimage?: () => void;
    oncancelimage?: () => void;
    // Whether Enter sends (Shift+Enter starts a line) or starts a line
    // (Ctrl+Enter sends). A setting; on by default.
    enterSends?: boolean;
    // The message the next one replies to, quoted from the loaded history.
    replyingTo?: Quote | null;
    oncancelreply?: () => void;
    // The draft is a new version of one of this account's messages.
    editing?: boolean;
    oncanceledit?: () => void;
    // Who else is typing here, and whether more are than named.
    typing?: string[];
    typingCut?: boolean;
    // Called on each change of the draft; absent while this account does
    // not send typing notices.
    ontyping?: () => void;
    onchange?: (body: string) => void;
  } = $props();

  // The core's limit is 16 KiB of UTF-8; this length is only a first stop.
  const MAX_DRAFT = 16 * 1024;
  let sending = $state(false);
  let explaining = $state(false);
  // Starts at the version the composer mounts with, so mounting again (after
  // settings or a verification) keeps the draft the caller kept.
  // svelte-ignore state_referenced_locally
  let lastVersion = draftVersion;
  let form = $state<HTMLFormElement | null>(null);

  const notEncrypted = $derived(encryption === 'not_encrypted');

  $effect(() => {
    if (draftVersion !== lastVersion) {
      lastVersion = draftVersion;
      draft = '';
    }
  });

  const failureText: Record<SendFailure, string> = {
    confirmation_required: 'Not sent: this room is not encrypted.',
    device_not_verified: 'Not sent: verify this device first.',
    identity_changed: 'Not sent: someone in this room changed their encryption identity.',
    not_joined: 'Not sent: you are not in this room.',
    rejected: 'Not sent: the homeserver refused it.',
    failed: 'Not sent.'
  };

  function stateText(message: PendingMessage): string {
    switch (message.state) {
      case 'queued':
        return 'Waiting to send…';
      case 'sending':
        return 'Sending…';
      case 'sent':
        return 'Sent.';
      case 'unknown':
        return 'Delivery unknown: the connection failed. Retrying cannot send it twice.';
      default:
        return message.failure ? (failureText[message.failure] ?? failureText.failed) : failureText.failed;
    }
  }

  /** Submit a snapshot and clear it only if no newer text replaced it during the request. */
  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (sending || !draft.trim() || byteLength(draft) > MAX_DRAFT_BYTES) return;
    const submitted = draft;
    const room = roomId;
    sending = true;
    try {
      if (await onsend(submitted) && room === roomId && draft === submitted) draft = '';
    } finally {
      sending = false;
    }
  }

  // See `composerKey` for which keys send.
  // A pasted image is attached instead of pasted as text; a paste with text
  // stays text (see `pastedImage`).
  function paste(event: ClipboardEvent) {
    if (!onpasteimage) return;
    const pasted = pastedImage(event.clipboardData);
    if (pasted.kind === 'none') return;
    event.preventDefault();
    onpasteimage(pasted);
  }

  function keydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && (replyingTo || editing)) {
      event.preventDefault();
      if (editing) oncanceledit();
      else oncancelreply();
      return;
    }
    if (composerKey(event, enterSends) === 'send') {
      event.preventDefault();
      form?.requestSubmit();
    }
  }
</script>

<div class="composer-area">
  {#if pending.length > 0}
    <ol class="pending" aria-label="Messages you sent">
      {#each pending as message (message.localId)}
        {@const queued = toDate(message.queuedAt)}
        <li>
          {#if message.kind === 'image'}
            <p class="pending-image"><Icon name="image" />Image</p>
          {:else if message.kind === 'file'}
            <p class="pending-image">
              <Icon name="paperclip" /><span class="pending-kind">File:</span>
              <bdi>{message.body}</bdi>
            </p>
          {:else if message.kind === 'edit'}
            <p dir="auto"><span class="pending-kind">Edit:</span> {message.body}</p>
          {:else}
            <p dir="auto">{message.body}</p>
          {/if}
          <p class="note" role={message.state === 'failed' || message.state === 'unknown' ? 'alert' : null}>
            {#if queued}
              <time datetime={queued.toISOString()} title={'Queued on this device ' + fullTime(queued)}
                >{clockTime(queued)}</time
              > ·
            {/if}
            {stateText(message)}
          </p>
          {#if message.state === 'failed' && message.failure === 'confirmation_required'}
            <button type="button" onclick={() => onallow(message.localId)}>Send unencrypted</button>
          {/if}
          {#if message.state === 'failed' || message.state === 'unknown'}
            <button type="button" onclick={() => onretry(message.localId)}>Retry</button>
          {/if}
          {#if message.state === 'failed' || message.state === 'unknown' || message.state === 'queued'}
            <button type="button" onclick={() => ondiscard(message.localId)}>Discard</button>
          {/if}
        </li>
      {/each}
    </ol>
  {/if}

  {#if imageDraft}
    {#key imageDraft.preview.handle}
      <ImageDraftView
        draft={imageDraft}
        sending={sendingImage}
        blocked={blocked !== null}
        onsend={onsendimage}
        oncancel={oncancelimage}
      />
    {/key}
  {/if}
  {#if imageError}
    <p class="error image-error" role="alert">{imageError}</p>
  {/if}

  <p class="typing" aria-live="polite">
    {#if typing.length > 2 || (typing.length > 0 && typingCut)}
      Several people are typing…
    {:else if typing.length === 2}
      <bdi>{typing[0]}</bdi> and <bdi>{typing[1]}</bdi> are typing…
    {:else if typing.length === 1}
      <bdi>{typing[0]}</bdi> is typing…
    {/if}
  </p>

  {#if editing}
    <div class="replying">
      <p>Editing your message</p>
      <button type="button" class="link" onclick={oncanceledit}>Cancel edit</button>
    </div>
  {:else if replyingTo}
    <div class="replying">
      <p>
        Replying to <bdi>{replyingTo.sender}</bdi>: <span dir="auto">{replyingTo.text}</span>
      </p>
      <button type="button" class="link" onclick={oncancelreply}>Cancel reply</button>
    </div>
  {/if}

  <form class="composer" class:plain={notEncrypted} bind:this={form} onsubmit={submit}>
    {#if notEncrypted}
      <!-- The warning sits on the composer, where the risk is. -->
      <div class="plain-warning">
        <span aria-hidden="true"><EncryptionIcon encryption="not_encrypted" size="bar" /></span>
        <p>
          <strong>Not encrypted.</strong> Messages in this room can be read by the server and anyone
          who joins.
        </p>
        <button
          type="button"
          class="link"
          aria-expanded={explaining}
          aria-controls="plain-more"
          onclick={() => (explaining = !explaining)}
        >
          Learn more
        </button>
        {#if explaining}
          <p id="plain-more" class="more">
            Your homeserver stores what you send here as readable text, and so does every other
            server with people in this room. People who join later can read the history too. A room
            admin can turn encryption on; it cannot be turned off again.
          </p>
        {/if}
      </div>
    {/if}
    <div class="composer-box">
      <button
        type="button"
        class="attach"
        aria-label={attaching ? 'Choosing an image…' : 'Attach image'}
        title="Attach image"
        disabled={blocked !== null || attaching || imageDraft !== null}
        onclick={onattach}
      >
        <Icon name="image" />
      </button>
      <button
        type="button"
        class="attach"
        aria-label={attachingFile ? 'Choosing a file…' : 'Attach a file'}
        title="Attach a file"
        disabled={blocked !== null || attachingFile}
        onclick={onattachfile}
      >
        <Icon name="paperclip" />
      </button>
      <label for="composer-text" class="visually-hidden"
        >{notEncrypted ? 'Message (not encrypted)' : 'Message'}</label
      >
      <textarea
        id="composer-text"
        bind:this={textarea}
        rows="1"
        maxlength={MAX_DRAFT}
        placeholder={'Message #' + isolate(roomName)}
        bind:value={draft}
        disabled={blocked !== null}
        dir="auto"
        aria-keyshortcuts={enterSends ? 'Enter' : 'Control+Enter Meta+Enter'}
        onkeydown={keydown}
        onpaste={paste}
        oninput={(event) => { onchange(event.currentTarget.value); ontyping?.(); }}
      ></textarea>
      {#if encryption === 'encrypted'}
        <span class="enc-note"><Icon name="lock" />Encrypted</span>
      {/if}
      <button
        type="submit"
        class="send"
        aria-label={sending ? 'Sending…' : 'Send'}
        title="Send"
        disabled={blocked !== null || sending || !draft.trim() || byteLength(draft) > MAX_DRAFT_BYTES}
      >
        <Icon name="send" />
      </button>
    </div>
    {#if blocked}
      <p class="note">{blocked}</p>
    {/if}
  </form>
</div>
