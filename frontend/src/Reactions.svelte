<script lang="ts">
  import { QUICK_REACTIONS, type ReactionCount } from './timeline';

  // The reactions under a text message or an image: the quick reactions
  // while they are open, then a chip for each reaction. The owner opens the
  // quick reactions with its React action (MessageActions) and closes them
  // in `onpicked`. Keys are the senders' text, shown isolated.
  let {
    reactions = [],
    picking = false,
    onreact,
    onunreact,
    onpicked = () => {}
  }: {
    // The reactions to the item, the most used first.
    reactions?: ReactionCount[];
    // Whether the quick reactions are open.
    picking?: boolean;
    // Reacts with a key, or takes back this account's reaction (by its
    // event); absent where reacting is not offered.
    onreact?: (key: string) => void;
    onunreact?: (reactionEventId: string) => void;
    // A quick reaction was chosen: the owner closes them.
    onpicked?: () => void;
  } = $props();
</script>

{#if picking && onreact}
  <div class="quick-reactions" role="group" aria-label="Quick reactions" data-capture="skip">
    {#each QUICK_REACTIONS as key (key)}
      <button
        type="button"
        class="reaction"
        aria-label={'React with ' + key}
        onclick={() => {
          onpicked();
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
        onclick={() => (reaction.mine !== null ? onunreact?.(reaction.mine) : onreact?.(reaction.key))}
      >
        <bdi>{reaction.key}</bdi>
        <span class="count">{reaction.count}</span>
      </button>
    {/each}
  </div>
{/if}
