// The "Copy text" string of a message (ADR-0076): the message as shown, with
// no Markdown marks. Pure function, no DOM and no host calls. It reads the
// core's block tree, not the shown blocks, because those drop a link target
// past the link budget; a copy keeps every target.
import type { TextBlock, TextSpan } from '../../crates/contracts/generated/contracts';
import { shownText } from './formatted.ts';

/** Prefixes each line of `text` with `first` on the first line and `rest` on the others; empty lines get no trailing space. */
function prefixed(text: string, first: string, rest: string): string {
  return text
    .split('\n')
    .map((line, index) => {
      const mark = index === 0 ? first : rest;
      return line === '' ? mark.trimEnd() : mark + line;
    })
    .join('\n');
}

/** The spans of a paragraph or heading as text. A link shows as `label (address)`. */
function spansText(spans: readonly TextSpan[]): string {
  let out = '';
  let label = '';
  let link: string | null = null;
  const flush = () => {
    out += label;
    if (link !== null && label.trim() !== link.trim()) out += ` (${link})`;
    label = '';
    link = null;
  };
  for (const span of spans) {
    if (span.kind === 'break') {
      flush();
      out += '\n';
      continue;
    }
    // Spans of one link in a row are one label.
    if (span.link !== link) flush();
    link = span.link;
    label += span.text;
  }
  flush();
  return out;
}

/** The blocks of one item: a blank line between them, but a nested list follows on the next line. */
function itemText(blocks: readonly TextBlock[]): string {
  let out = '';
  blocks.forEach((block, index) => {
    if (index > 0) out += block.kind === 'list' ? '\n' : '\n\n';
    out += blockText(block);
  });
  return out;
}

function blockText(block: TextBlock): string {
  switch (block.kind) {
    case 'paragraph':
    case 'heading':
      return spansText(block.spans);
    case 'code':
      return block.text.endsWith('\n') ? block.text.slice(0, -1) : block.text;
    case 'quote':
      return prefixed(blocksText(block.blocks), '> ', '> ');
    case 'list': {
      // Same start rule as `formatted.ts`.
      const start = block.start !== null && Number.isSafeInteger(block.start) && block.start >= 0 ? block.start : 1;
      return block.items
        .map((item, index) => {
          const marker = block.start === null ? '• ' : `${start + index}. `;
          return prefixed(itemText(item.blocks), marker, ' '.repeat(marker.length));
        })
        .join('\n');
    }
    case 'rule':
      return '———';
    default:
      return '';
  }
}

function blocksText(blocks: readonly TextBlock[]): string {
  return blocks.map(blockText).join('\n\n');
}

/** The message as plain text for the Copy text button. */
export function messageText(body: string, formatted: readonly TextBlock[] | null | undefined): string {
  // The page shows the plain body in these cases, so the copy is the body.
  if (shownText(formatted, false) === null || !formatted) return body;
  return blocksText(formatted);
}
