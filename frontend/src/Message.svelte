<script lang="ts">
  import type { TextBlock } from '../../crates/contracts/generated/contracts';
  import MessageActions from './MessageActions.svelte';
  import MessageCopy from './MessageCopy.svelte';
  import MessageText from './MessageText.svelte';
  import PersonName from './PersonName.svelte';
  import { avatarColour, initials, personText, shownName } from './people';
  import { clockTime, fullTime, toDate } from './time';
  import { bodyParts } from './links';
  import { shownText } from './formatted';
  import { QUICK_REACTIONS, type Quote, type ReactionCount } from './timeline';

  let {
    name,
    names = new Map(),
    body,
    formatted = null,
    time = null,
    quote = null,
    edited = false,
    onreply,
    onedit,
    ondelete,
    reactions = [],
    onreact,
    onunreact,
    onpin,
    onreport,
    onlink,
    captureBlocked = true
  }: {
    // The sender's user ID.
    name: string;
    // The room's known display names, by user ID.
    names?: ReadonlyMap<string, string>;
    body: string;
    // The body as formatted text from the core (ADR-0075), or null to show
    // `body` as plain text.
    formatted?: TextBlock[] | null;
    time?: number | null;
    // What this message replies to: a quote from the loaded history,
    // 'missing' when that message is not loaded, or null for no reply.
    quote?: Quote | 'missing' | null;
    // The text is the sender's newest edit.
    edited?: boolean;
    // Starts a reply to this message; absent where replying is not offered.
    onreply?: () => void;
    // Starts editing this message; only for this account's own messages.
    onedit?: () => void;
    // Asks to delete this message; only for this account's own messages.
    ondelete?: () => void;
    // The reactions to this message, the most used first.
    reactions?: ReactionCount[];
    // Reacts with a key, or takes back this account's reaction (by its
    // event); absent where reacting is not offered.
    onreact?: (key: string) => void;
    onunreact?: (reactionEventId: string) => void;
    // Pins this message for the room; absent where pinning is not offered.
    onpin?: () => void;
    // Reports this message; only for other people's messages.
    onreport?: () => void;
    // Asks the core to open a link; without it, links stay plain text.
    onlink?: (url: string) => void;
    // Screen capture is blocked in Settings, so no image copy is made. Blocked
    // unless told otherwise.
    captureBlocked?: boolean;
  } = $props();

  // Whether the quick reactions are open.
  let picking = $state(false);
  // The article, which the image copy paints.
  let article = $state<HTMLElement | null>(null);

  // The sender's homeserver sets this time; a value no date can show is left out.
  const date = $derived(toDate(time));
  const label = $derived(personText(name, names));
  // Formatted text when the core sent it and it is within the page's
  // limits; otherwise the plain body.
  const text = $derived(shownText(formatted, onlink !== undefined));
</script>

<!-- Names are isolated with <bdi> and bodies with dir="auto", so bidi control
     characters in one message cannot reorder text outside it. All text is
     rendered as escaped text, never as HTML. -->
<article class="message" aria-label={'Message from ' + label} bind:this={article}>
  <span class="avatar {avatarColour(name)}" aria-hidden="true">{initials(name)}</span>
  <div class="message-body">
    <div class="message-head">
      <strong class="sender"><PersonName userId={name} name={shownName(name, names)} /></strong>
      {#if date}
        <time datetime={date.toISOString()} title={fullTime(date)}>{clockTime(date)}</time>
      {/if}
      {#if edited}
        <span class="edited">(edited)</span>
      {/if}
      <!-- One group, so a design can float the bars above a message
           bubble (style.css); elsewhere it is not a box of its own. Its
           frame stays out of a copied image, as its bars do. -->
      <div class="message-tools" data-capture="skip">
        <MessageCopy sender={label} {body} {formatted} element={article} blocked={captureBlocked} />
        <MessageActions
          sender={label}
          reacting={picking}
          onreact={onreact && (() => (picking = !picking))}
          {onreply}
          {onedit}
          {ondelete}
          {onpin}
          {onreport}
        />
      </div>
    </div>
    {#if quote === 'missing'}
      <p class="reply-quote">In reply to an earlier message</p>
    {:else if quote}
      <p class="reply-quote">
        In reply to <PersonName userId={quote.sender} name={shownName(quote.sender, names)} />: <span
          dir="auto">{quote.text}</span
        >
      </p>
    {/if}
    <!-- A link is a button that asks the core, never an anchor: the page
         navigates nowhere, and the core shows the full address first. -->
    {#if text}
      <MessageText blocks={text} {onlink} />
    {:else}
      <p dir="auto">
        {#if onlink}{#each bodyParts(body) as part, at (at)}{#if 'link' in part}<button
                type="button"
                class="link body-link"
                title={'Open ' + part.link}
                onclick={() => onlink(part.link)}>{part.link}</button
              >{:else}{part.text}{/if}{/each}{:else}{body}{/if}
      </p>
    {/if}
    {#if picking && onreact}
      <div class="quick-reactions" role="group" aria-label="Quick reactions" data-capture="skip">
        {#each QUICK_REACTIONS as key (key)}
          <button
            type="button"
            class="reaction"
            aria-label={'React with ' + key}
            onclick={() => {
              picking = false;
              onreact(key);
            }}>{key}</button
          >
        {/each}
      </div>
    {/if}
    {#if reactions.length > 0}
      <div class="reactions" role="group" aria-label="Reactions" data-capture="skip">
        {#each reactions as reaction (reaction.key)}
          <button
            type="button"
            class="reaction"
            class:mine={reaction.mine !== null}
            aria-pressed={reaction.mine !== null}
            disabled={reaction.mine !== null ? !onunreact : !onreact}
            onclick={() =>
              reaction.mine !== null ? onunreact?.(reaction.mine) : onreact?.(reaction.key)}
          >
            <bdi>{reaction.key}</bdi>
            <span class="count">{reaction.count}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>
</article>
