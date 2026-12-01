// Formatted message text (ADR-0075). The core parses a formatted message's
// Markdown body into a closed tree of blocks and spans; this module turns
// that tree into what `MessageText.svelte` shows. Pure functions, no host
// calls, no HTML: every text stays text, and a link is only an address the
// page hands to the core, which asks before anything opens (ADR-0024).
import type {
  TEXT_DEPTH_MAX as CONTRACT_TEXT_DEPTH_MAX,
  TextBlock,
  TextMark,
  TextSpan
} from '../../crates/contracts/generated/contracts';
import { bodyParts, MAX_LINKS } from './links.ts';

/**
 * Most quotes and lists nested in one message. Typed as the contract's
 * literal, so a change there fails the type check here. The core flattens
 * deeper ones; a tree that is still deeper shows as plain text.
 */
export const TEXT_DEPTH_MAX: typeof CONTRACT_TEXT_DEPTH_MAX = 8;

/** Text with its marks, in a fixed order and each at most once. */
export type Run = { text: string; marks: TextMark[] };

/** One piece of a paragraph or heading. */
export type Piece =
  | { kind: 'text'; run: Run }
  | { kind: 'link'; link: string; runs: Run[] }
  | { kind: 'break' };

/** A block as shown. */
export type ShownBlock =
  | { kind: 'paragraph'; pieces: Piece[] }
  | { kind: 'heading'; level: number; pieces: Piece[] }
  | { kind: 'code'; text: string }
  | { kind: 'quote'; blocks: ShownBlock[] }
  | { kind: 'list'; start: number | null; items: ShownBlock[][] }
  | { kind: 'rule' };

const MARK_ORDER: readonly TextMark[] = ['strong', 'emphasis', 'strike', 'code'];

/** The known marks of `marks`, in a fixed order, each once. */
function cleanMarks(marks: readonly TextMark[]): TextMark[] {
  return MARK_ORDER.filter((mark) => marks.includes(mark));
}

/** Counts the links one message shows, up to `MAX_LINKS`. */
type LinkBudget = { left: number };

/** `spans` as pieces; links only when `linking`, and only within `budget`. */
function piecesOf(spans: readonly TextSpan[], linking: boolean, budget: LinkBudget): Piece[] {
  const pieces: Piece[] = [];
  for (const span of spans) {
    if (span.kind === 'break') {
      pieces.push({ kind: 'break' });
      continue;
    }
    const run: Run = { text: span.text, marks: cleanMarks(span.marks) };
    if (run.text === '') continue;
    const last = pieces.at(-1);
    if (linking && span.link !== null) {
      // Spans of one link in a row are one button.
      if (last?.kind === 'link' && last.link === span.link) {
        last.runs.push(run);
      } else if (budget.left > 0) {
        budget.left -= 1;
        pieces.push({ kind: 'link', link: span.link, runs: [run] });
      } else {
        pieces.push({ kind: 'text', run });
      }
      continue;
    }
    // Bare web addresses in text, as in plain messages; never in code.
    if (!linking || run.marks.includes('code') || budget.left === 0) {
      pieces.push({ kind: 'text', run });
      continue;
    }
    for (const part of bodyParts(run.text)) {
      if ('link' in part && budget.left > 0) {
        budget.left -= 1;
        pieces.push({ kind: 'link', link: part.link, runs: [{ text: part.link, marks: run.marks }] });
      } else {
        const text = 'link' in part ? part.link : part.text;
        pieces.push({ kind: 'text', run: { text, marks: run.marks } });
      }
    }
  }
  return pieces;
}

/** `blocks` as shown at `depth`, or null when nested past the limit. */
function shownAt(
  blocks: readonly TextBlock[],
  depth: number,
  linking: boolean,
  budget: LinkBudget
): ShownBlock[] | null {
  const shown: ShownBlock[] = [];
  for (const block of blocks) {
    switch (block.kind) {
      case 'paragraph':
        shown.push({ kind: 'paragraph', pieces: piecesOf(block.spans, linking, budget) });
        break;
      case 'heading':
        shown.push({
          kind: 'heading',
          level: Math.min(6, Math.max(1, Math.trunc(block.level) || 1)),
          pieces: piecesOf(block.spans, linking, budget)
        });
        break;
      case 'code':
        shown.push({ kind: 'code', text: block.text });
        break;
      case 'quote': {
        if (depth >= TEXT_DEPTH_MAX) return null;
        const inner = shownAt(block.blocks, depth + 1, linking, budget);
        if (inner === null) return null;
        shown.push({ kind: 'quote', blocks: inner });
        break;
      }
      case 'list': {
        if (depth >= TEXT_DEPTH_MAX) return null;
        const items: ShownBlock[][] = [];
        for (const item of block.items) {
          const inner = shownAt(item.blocks, depth + 1, linking, budget);
          if (inner === null) return null;
          items.push(inner);
        }
        const start =
          block.start === null || !Number.isSafeInteger(block.start) || block.start < 0 ? null : block.start;
        shown.push({ kind: 'list', start: block.start === null ? null : (start ?? 1), items });
        break;
      }
      case 'rule':
        shown.push({ kind: 'rule' });
        break;
      default:
        // A kind this page does not know: show the plain body instead.
        return null;
    }
  }
  return shown;
}

/**
 * The formatted text to show for a message, or null to show its plain
 * `body` instead: when there is none, or when it is nested past
 * `TEXT_DEPTH_MAX`. Links become pieces only when `linking` (the page can
 * ask the core to open them), at most `MAX_LINKS` in the message.
 */
export function shownText(blocks: readonly TextBlock[] | null | undefined, linking: boolean): ShownBlock[] | null {
  if (!blocks || blocks.length === 0) return null;
  return shownAt(blocks, 0, linking, { left: MAX_LINKS });
}
