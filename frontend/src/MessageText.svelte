<script lang="ts">
  import type { TextMark } from '../../crates/contracts/generated/contracts';
  import type { Piece, ShownBlock } from './formatted';

  let {
    blocks,
    onlink
  }: {
    // Formatted message text from `shownText` (ADR-0075).
    blocks: ShownBlock[];
    // Asks the core to open a link; `shownText` makes link pieces only
    // when the page has this.
    onlink?: (url: string) => void;
  } = $props();
</script>

<!-- Formatted text (ADR-0075) from fixed elements only: every text is
     escaped text, never HTML. A link is a button that asks the core, never
     an anchor. A heading is a styled paragraph, not a page heading. Each
     block has dir="auto", so its direction is its own. The inline snippets
     are written without white space between their tags, which would show. -->
{#snippet marked(text: string, marks: TextMark[], at: number)}{#if at >= marks.length}{text}{:else if marks[at] === 'strong'}<strong
      >{@render marked(text, marks, at + 1)}</strong
    >{:else if marks[at] === 'emphasis'}<em>{@render marked(text, marks, at + 1)}</em
    >{:else if marks[at] === 'strike'}<s>{@render marked(text, marks, at + 1)}</s
    >{:else}<code class="text-code">{@render marked(text, marks, at + 1)}</code>{/if}{/snippet}

{#snippet inline(pieces: Piece[])}{#each pieces as piece, at (at)}{#if piece.kind === 'break'}<br />{:else if piece.kind === 'link'}<button
        type="button"
        class="link body-link"
        title={'Open ' + piece.link}
        onclick={() => onlink?.(piece.link)}
        >{#each piece.runs as run, r (r)}{@render marked(run.text, run.marks, 0)}{/each}</button
      >{:else}{@render marked(piece.run.text, piece.run.marks, 0)}{/if}{/each}{/snippet}

{#snippet blockList(list: ShownBlock[])}
  {#each list as block, at (at)}
    {#if block.kind === 'paragraph'}
      <p dir="auto">{@render inline(block.pieces)}</p>
    {:else if block.kind === 'heading'}
      <p dir="auto" class="text-heading text-h{block.level}">{@render inline(block.pieces)}</p>
    {:else if block.kind === 'code'}
      <pre class="text-block-code" dir="auto"><code>{block.text}</code></pre>
    {:else if block.kind === 'quote'}
      <blockquote class="text-quote" dir="auto">{@render blockList(block.blocks)}</blockquote>
    {:else if block.kind === 'list' && block.start === null}
      <ul class="text-list">
        {#each block.items as item, i (i)}
          <li dir="auto">{@render blockList(item)}</li>
        {/each}
      </ul>
    {:else if block.kind === 'list'}
      <ol class="text-list" start={block.start}>
        {#each block.items as item, i (i)}
          <li dir="auto">{@render blockList(item)}</li>
        {/each}
      </ol>
    {:else}
      <hr class="text-rule" />
    {/if}
  {/each}
{/snippet}

<div class="message-text" dir="auto">{@render blockList(blocks)}</div>
