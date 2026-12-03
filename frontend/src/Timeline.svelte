<script lang="ts">
  import type { Snippet } from 'svelte';
  import type {
    ContactStatus,
    RoomEncryption,
    TimelineEvents,
    TimelineItem
  } from '../../crates/contracts/generated/contracts';
  import EncryptionIcon from './EncryptionIcon.svelte';
  import Icon from './Icon.svelte';
  import IconAction from './IconAction.svelte';
  import FileMessage from './FileMessage.svelte';
  import ImageMessage from './ImageMessage.svelte';
  import Message from './Message.svelte';
  import MessageActions from './MessageActions.svelte';
  import PersonName from './PersonName.svelte';
  import RoomPicture from './RoomPicture.svelte';
  import type { RoomPictures } from './roomPictures';
  import { personText, shownName } from './people';
  import { stateParts } from './stateText';
  import { deletedParts, itemShown, otherParts } from './eventText';
  import { clockTime, dayDividers, fullTime, toDate } from './time';
  import { DEFAULT_SETTINGS } from './preferences';
  import { applyRelations, newestEvent, quoteOf, type ShownItem } from './timeline';

  let {
    title,
    roomId = '',
    encryption = 'unknown',
    items,
    hasOlder,
    loading,
    error,
    onolder,
    contact = null,
    favourite = false,
    favouriteBusy = false,
    onfavourite,
    menu,
    headerAction,
    headerNotice,
    onreply,
    ownUserId = null,
    onedit,
    ondelete,
    onreport,
    onpin,
    focusEvent = null,
    onreact,
    onunreact,
    unreadFrom = null,
    onread,
    readBy = [],
    onlink,
    pictureId = null,
    pictures = null,
    onloadpicture,
    names = new Map(),
    events = DEFAULT_SETTINGS.timelineEvents,
    captureProtection = true
  }: {
    title: string;
    // The room the items come from; images are loaded from it.
    roomId?: string;
    encryption?: RoomEncryption;
    items: TimelineItem[];
    hasOlder: boolean;
    loading: boolean;
    error: string | null;
    onolder: () => void;
    // The other person in a direct-message room, if this is one.
    contact?: ContactStatus | null;
    // Whether the room is in Favourites, and the star that changes it;
    // absent where room groups are not offered.
    favourite?: boolean;
    // A favourite change is being saved: the star waits.
    favouriteBusy?: boolean;
    onfavourite?: () => void;
    // The call button, before the room menu, and a notice under the header.
    headerAction?: Snippet;
    headerNotice?: Snippet;
    // The room menu, at the end of the header. People are verified from the
    // member panel, not here.
    menu?: Snippet;
    // Starts a reply to a message; absent where replying is not offered.
    onreply?: (eventId: string) => void;
    // This account's user ID: its own messages can be edited.
    ownUserId?: string | null;
    // Starts editing one of this account's messages; absent where editing
    // is not offered.
    onedit?: (eventId: string, body: string) => void;
    // Asks to delete one of this account's messages; absent where deleting
    // is not offered.
    ondelete?: (eventId: string) => void;
    onpin?: (eventId: string) => void;
    onreport?: (eventId: string, sender: string) => void;
    focusEvent?: string | null;
    // Reacts to a message, or takes back this account's reaction by its
    // event; absent where reacting is not offered.
    onreact?: (eventId: string, key: string) => void;
    onunreact?: (reactionEventId: string) => void;
    // The first unread message when the room opened: a "New messages" line
    // goes before it.
    unreadFrom?: string | null;
    // Called with the newest event once the reader has seen it: the window
    // has focus and the timeline is at its end.
    onread?: (eventId: string) => void;
    // Who else has read up to the newest event.
    readBy?: string[];
    // Asks the core to open a link from a message.
    onlink?: (url: string) => void;
    // The room's current picture, the pictures loaded so far, and the
    // request to load this room's; absent where pictures are not offered
    // (ADR-0041). The button shows only while the picture is not loaded.
    pictureId?: string | null;
    pictures?: RoomPictures | null;
    onloadpicture?: () => void;
    // The room's known display names, by user ID: shown beside each ID.
    names?: ReadonlyMap<string, string>;
    // Which kinds of room changes and other events to show (the account's
    // settings).
    events?: TimelineEvents;
    // Screen capture is blocked in Settings: messages offer no image copy.
    captureProtection?: boolean;
  } = $props();

  // Edits, deletions and reactions are not lines of their own: each message
  // shows its newest edit and its reactions, or that it was deleted.
  // Room changes, other events and deleted messages whose switch is off in
  // the settings are left out.
  const shown = $derived(
    applyRelations(items, ownUserId).filter((item) => itemShown(item, events))
  );

  // Fixed text per trust level; the core sends codes only.
  const trustText: Record<string, string> = {
    verified: 'Verified',
    unverified: 'Not verified',
    changed: 'Identity changed',
    verified_changed: 'Identity changed since you verified them',
    no_identity: 'Has not set up encryption',
    unknown: 'Checking…'
  };

  const startsWithGap = $derived(shown[0]?.kind === 'gap');
  // Fixed text per notice; the core sends codes only.
  const noticeText: Record<string, string> = {
    undecryptable: 'Encrypted message. This device has no key for it.',
    withheld: 'Encrypted message. The sender did not share its key with this device.',
    untrusted_sender:
      'Encrypted message from a device its owner has not verified. It is not shown, because it could come from a device they never added.',
    deleted: 'Message deleted.'
  };
  // A notice code this build does not know (the core never sends one).
  const unknownNotice = 'A message that is not shown.';
  const key = (item: ShownItem, index: number) =>
    item.kind === 'gap' ? 'gap-' + index : item.event_id;

  // A "Today", "Yesterday" or date line where the day changes. Items stay in
  // the order the homeserver gave; their times are not used to sort.
  const timeOf = (item: ShownItem) => (item.kind === 'gap' ? null : item.origin_server_ts);
  const dividers = $derived(dayDividers(shown.map(timeOf), new Date()));

  // The image whose quick reactions are open, from its bar's React action;
  // one at a time. A text message keeps its own (Message.svelte).
  let reactingTo = $state<string | null>(null);
  const toggleReacting = (eventId: string) => (reactingTo = reactingTo === eventId ? null : eventId);

  // The timeline stays at the newest message while the reader is there; it
  // does not move when they have scrolled up to read older ones. Where the
  // reader is comes from scrolling, not from measuring during an update: by
  // then a tall new message may already be in the page.
  let scroller = $state<HTMLElement | null>(null);
  /** Focus a loaded search hit and stop following the newest message while it is selected. */
  function focusSearchHit() {
    if (!focusEvent || !scroller) return;
    const target = [...scroller.querySelectorAll<HTMLElement>('[data-event-id]')]
      .find((element) => element.dataset.eventId === focusEvent);
    if (target) {
      atEnd = false;
      target.scrollIntoView({ block: 'center' });
      target.focus({ preventScroll: true });
    }
  }
  $effect(focusSearchHit);
  let atEnd = $state(true);
  function scrolled() {
    if (scroller) atEnd = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 80;
  }

  // The newest event counts as read only while the reader can see it: the
  // window has focus and the timeline is at its end.
  let attention = $state(0);
  let reported: string | null = null;
  $effect(() => {
    void attention;
    const newest = newestEvent(items);
    if (!onread || !atEnd || newest === null || newest === reported) return;
    if (typeof document === 'undefined' || !document.hasFocus()) return;
    reported = newest;
    onread(newest);
  });
  $effect(() => {
    // An emptied timeline is a room being opened: it starts at the newest.
    if (items.length === 0) atEnd = true;
    if (scroller && atEnd) scroller.scrollTop = scroller.scrollHeight;
  });
</script>

<svelte:window onfocus={() => (attention += 1)} />

<section class="timeline" aria-labelledby="timeline-heading">
  <header class="chat-header">
    <EncryptionIcon {encryption} size="large" />
    {#if contact}
      <RoomPicture {pictures} {roomId} {pictureId} size="large" onload={onloadpicture} />
      <div class="room-title">
        <h2 id="timeline-heading">
          <bdi>{title}</bdi>
          {#if contact.trust === 'verified'}
            <span class="verified-shield"><Icon name="shield" /></span>
          {/if}
        </h2>
        <p class="contact-id">
          <bdi>{contact.userId}</bdi> · {trustText[contact.trust] ?? trustText.unknown}
        </p>
      </div>
    {:else}
      <RoomPicture {pictures} {roomId} {pictureId} size="large" onload={onloadpicture}>
        <Icon name="hash" class="hash" />
      </RoomPicture>
      <h2 id="timeline-heading"><bdi>{title}</bdi></h2>
    {/if}
    {#if onfavourite}
      <IconAction
        icon="star"
        class="favourite-toggle"
        label={favourite ? 'Remove from favourites' : 'Add to favourites'}
        name="Favourite"
        pressed={favourite}
        filled={favourite}
        disabled={favouriteBusy}
        tip="below"
        onclick={onfavourite}
      >
        <bdi>{title}</bdi>
      </IconAction>
    {/if}
    {#if headerAction}
      <span class="header-action">{@render headerAction()}</span>
    {/if}
    {#if menu}
      <span class="header-end">{@render menu()}</span>
    {/if}
  </header>
  {#if headerNotice}{@render headerNotice()}{/if}
  <div class="scroller" bind:this={scroller} onscroll={scrolled}>
    <div class="stream">
      <button type="button" disabled={!hasOlder || loading} class="older" onclick={onolder}>
        {loading
          ? 'Loading…'
          : hasOlder
            ? 'Load older messages'
            : startsWithGap
              ? 'Older messages not shown'
              : 'Start of history'}
      </button>
      {#if error}
        <p role="alert" class="error">{error}</p>
      {/if}
      {#if shown.length === 0 && hasOlder && !loading}
        <!-- The core leaves out what the settings hide, so a page of them
             only is empty; say so rather than look like an empty room. -->
        <p class="gap">Nothing to show in the newest history. Your settings can hide some kinds of events.</p>
      {/if}
      <ol>
        {#each shown as item, index (key(item, index))}
          <li data-event-id={item.kind === 'gap' ? undefined : item.event_id}
            tabindex="-1"
            class:search-selected={focusEvent !== null && item.kind !== 'gap' && item.event_id === focusEvent}
            class:own={ownUserId !== null && item.kind !== 'gap' && item.sender === ownUserId}>
            {#if dividers[index]}
              <p class="day-divider"><span>{dividers[index]}</span></p>
            {/if}
            {#if unreadFrom !== null && item.kind !== 'gap' && item.event_id === unreadFrom}
              <p class="unread-divider"><span>New messages</span></p>
            {/if}
            {#if item.kind === 'message'}
              <Message
                name={item.sender}
                {names}
                body={item.body}
                formatted={item.formatted ?? null}
                time={item.origin_server_ts}
                quote={item.reply_to === null || item.reply_to === undefined
                  ? null
                  : (quoteOf(shown, item.reply_to) ?? 'missing')}
                edited={item.edited === true}
                onreply={onreply && (() => onreply(item.event_id))}
                onedit={onedit && ownUserId !== null && item.sender === ownUserId
                  ? () => onedit(item.event_id, item.body)
                  : undefined}
                ondelete={ondelete && ownUserId !== null && item.sender === ownUserId
                  ? () => ondelete(item.event_id)
                  : undefined}
                reactions={item.reactions ?? []}
                onreact={onreact && ((key) => onreact(item.event_id, key))}
                {onunreact}
                onpin={onpin && (() => onpin(item.event_id))}
                onreport={onreport && ownUserId !== null && item.sender !== ownUserId
                  ? () => onreport(item.event_id, item.sender)
                  : undefined}
                {onlink}
                captureBlocked={captureProtection}
              />
            {:else if item.kind === 'image'}
              <ImageMessage
                {roomId}
                {item}
                {names}
                reactions={item.reactions ?? []}
                picking={reactingTo === item.event_id}
                onreact={onreact && ((key) => onreact(item.event_id, key))}
                {onunreact}
                onpicked={() => (reactingTo = null)}
              />
            {:else if item.kind === 'file'}
              <FileMessage {roomId} {item} {names} />
            {:else if item.kind === 'notice'}
              {@const date = toDate(item.origin_server_ts)}
              <p class="notice">
                <span
                  ><PersonName userId={item.sender} name={shownName(item.sender, names)} />: {noticeText[
                    item.notice
                  ] ?? unknownNotice}</span
                >
                {#if date}
                  <time datetime={date.toISOString()} title={fullTime(date)}>{clockTime(date)}</time>
                {/if}
              </p>
            {:else if item.kind === 'state'}
              {@const date = toDate(item.origin_server_ts)}
              <p class="notice state-change">
                <span
                  >{#each stateParts(item.sender, item.change) as part, at (at)}{#if 'person' in part}<PersonName
                        userId={part.person}
                        name={shownName(part.person, names)}
                      />{:else if 'name' in part}<bdi>{part.name}</bdi
                      >{:else}{part.text}{/if}{/each}</span
                >
                {#if date}
                  <time datetime={date.toISOString()} title={fullTime(date)}>{clockTime(date)}</time>
                {/if}
              </p>
            {:else if item.kind === 'other'}
              {@const date = toDate(item.origin_server_ts)}
              {@const parts = (item.deleted ? deletedParts : otherParts)(item.sender, item.event, item.event_type)}
              <p class="notice other-event" class:state-change={!item.deleted}>
                <span
                  >{#each parts as part, at (at)}{#if 'person' in part}<PersonName
                        userId={part.person}
                        name={shownName(part.person, names)}
                      />{:else if 'name' in part}<bdi>{part.name}</bdi
                      >{:else}{part.text}{/if}{/each}</span
                >
                {#if date}
                  <time datetime={date.toISOString()} title={fullTime(date)}>{clockTime(date)}</time>
                {/if}
              </p>
            {:else}
              <p class="gap">Some messages are not shown here.</p>
            {/if}
            {#if item.kind === 'image' || item.kind === 'file' || item.kind === 'notice' || item.kind === 'other'}
              <div class="item-actions">
                <MessageActions
                  sender={personText(item.sender, names)}
                  reacting={reactingTo === item.event_id}
                  onreact={onreact && item.kind === 'image' ? () => toggleReacting(item.event_id) : undefined}
                  onreply={onreply && item.kind === 'image' ? () => onreply(item.event_id) : undefined}
                  onpin={onpin && item.kind !== 'notice' && item.kind !== 'other'
                    ? () => onpin(item.event_id)
                    : undefined}
                  onreport={onreport && ownUserId !== null && item.sender !== ownUserId
                    ? () => onreport(item.event_id, item.sender)
                    : undefined}
                />
              </div>
            {/if}
          </li>
        {/each}
      </ol>
      {#if readBy.length > 0}
        <p class="seen-by">
          Seen by {#each readBy as name, at (at)}{#if at > 0},
            {/if}<bdi>{name}</bdi>{/each}
        </p>
      {/if}
    </div>
  </div>
</section>
