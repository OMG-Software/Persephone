// The ringtone and the call tones (ADR-0073). Each sound is made in code
// from a few sine notes with Web Audio: no sound file, no media element and
// no network. The main window plays them, on the system's default output,
// because the page never has the call's audio devices (ADR-0043). They are
// local sounds only and never reach the call.
import type { CallStatus } from './bridge';

/** One note: its pitch, and when it starts and how long it sounds, in seconds. */
export type Note = { readonly hz: number; readonly start: number; readonly length: number };

/** One ring: two rising three-note chimes. It repeats every `RING_PERIOD_MS`. */
export const RING_NOTES: readonly Note[] = [
  { hz: 523.25, start: 0, length: 0.3 },
  { hz: 659.25, start: 0.14, length: 0.3 },
  { hz: 783.99, start: 0.28, length: 0.45 },
  { hz: 523.25, start: 0.9, length: 0.3 },
  { hz: 659.25, start: 1.04, length: 0.3 },
  { hz: 783.99, start: 1.18, length: 0.45 }
];
export const RING_PERIOD_MS = 3000;
/** How long one ring sounds, in seconds: the end of its last note. */
export const RING_SECONDS = Math.max(...RING_NOTES.map((note) => note.start + note.length));
/** Another device joined the call: two rising notes. */
export const JOIN_NOTES: readonly Note[] = [
  { hz: 587.33, start: 0, length: 0.12 },
  { hz: 880, start: 0.1, length: 0.2 }
];
/** Another device left the call: the same two notes, falling. */
export const LEAVE_NOTES: readonly Note[] = [
  { hz: 880, start: 0, length: 0.12 },
  { hz: 587.33, start: 0.1, length: 0.2 }
];
/** The loudest point of each sound, from 0 to 1. */
export const RING_VOLUME = 0.3;
export const TONE_VOLUME = 0.2;
/** At most one join or leave tone in this time, so a burst plays once. */
export const TONE_GAP_MS = 1000;

/** A participant's key: user ID and device ID, kept apart. */
function partyKey(party: { userId: string; deviceId: string }): string {
  return JSON.stringify([party.userId, party.deviceId]);
}

/**
 * Whether another device joined or left between two statuses of one call.
 * Only a change inside one active call counts: the members already there at
 * the join, and those gone when the call ends, make no tone. A join wins
 * over a leave in the same change.
 */
export function partyChange(before: CallStatus | null, after: CallStatus): 'join' | 'leave' | null {
  if (
    before === null ||
    before.phase !== 'active' ||
    after.phase !== 'active' ||
    before.roomId === null ||
    before.roomId !== after.roomId
  ) {
    return null;
  }
  const was = new Set(before.participants.map(partyKey));
  const now = new Set(after.participants.map(partyKey));
  if ([...now].some((key) => !was.has(key))) return 'join';
  if ([...was].some((key) => !now.has(key))) return 'leave';
  return null;
}

/**
 * Whether the ringtone plays: a ring is shown, this account's saved settings
 * have been read, the switch for that kind of ring is on and the call is not
 * deafened. `ringSound` is the switch for rings to this user (`direct`);
 * `roomCallRing` alone is the switch for calls that start in a room
 * (`room`). Until the settings are read the page has the defaults, which
 * ring, so an account that turned the ringtone off would ring until they
 * arrive.
 */
export function ringWanted(
  rings: { direct: number; room: number },
  settingsRead: boolean,
  ringSound: boolean,
  roomCallRing: boolean,
  deafened: boolean
): boolean {
  if (!settingsRead || deafened) return false;
  return (rings.direct > 0 && ringSound) || (rings.room > 0 && roomCallRing);
}

/** The parts of Web Audio that the player uses, so tests can stand in. */
export interface ToneParam {
  setValueAtTime(value: number, time: number): unknown;
  linearRampToValueAtTime(value: number, time: number): unknown;
  exponentialRampToValueAtTime(value: number, time: number): unknown;
}
export interface ToneNode {
  connect(destination: unknown): unknown;
}
export interface ToneOscillator extends ToneNode {
  type: string;
  frequency: ToneParam;
  start(time: number): void;
  stop(time: number): void;
}
export interface ToneGain extends ToneNode {
  gain: ToneParam;
}
export interface ToneContext {
  readonly currentTime: number;
  readonly state: string;
  readonly destination: unknown;
  createOscillator(): ToneOscillator;
  createGain(): ToneGain;
  resume(): Promise<void>;
}

/** The page's audio context, or null where Web Audio is missing or refused. */
function webAudio(): ToneContext | null {
  try {
    const Context = (globalThis as { AudioContext?: new () => ToneContext }).AudioContext;
    return Context === undefined ? null : new Context();
  } catch {
    return null;
  }
}

/** How long a note takes to fade in, in seconds, so it does not click. */
const ATTACK = 0.01;
/** The level a note fades to; an exponential ramp cannot reach 0. */
const SILENT = 0.0001;

/**
 * Plays the sounds. It makes its audio context at the first sound, and never
 * when no sound plays. A sound that cannot play is skipped, never retried.
 */
export class CallSounds {
  #make: () => ToneContext | null;
  #context: ToneContext | null | undefined = undefined;
  #ring: ReturnType<typeof setInterval> | null = null;
  // The notes of the newest ring, and when it ends on the audio clock. A
  // stop cuts them. No new ring is scheduled before that end, so these are
  // all the ring notes that can still sound: a suspended context does not
  // advance its clock, and without this a resume would play every ring that
  // was scheduled meanwhile, at once.
  #ringNotes: ToneOscillator[] = [];
  #ringEnds = Number.NEGATIVE_INFINITY;
  #lastTone = Number.NEGATIVE_INFINITY;
  #every: typeof setInterval;
  #cancel: typeof clearInterval;

  constructor(
    make: () => ToneContext | null = webAudio,
    every: typeof setInterval = setInterval,
    cancel: typeof clearInterval = clearInterval
  ) {
    this.#make = make;
    this.#every = every;
    this.#cancel = cancel;
  }

  #audio(): ToneContext | null {
    if (this.#context === undefined) this.#context = this.#make();
    const context = this.#context;
    // The page may play without a click (wry turns autoplay on), but a
    // context can still start suspended.
    if (context !== null && context.state === 'suspended') void context.resume().catch(() => {});
    return context;
  }

  /**
   * Plays `notes` and returns the ones that were scheduled, with the audio
   * clock reading that they start from.
   */
  #play(notes: readonly Note[], volume: number): { scheduled: ToneOscillator[]; at: number } {
    const scheduled: ToneOscillator[] = [];
    const context = this.#audio();
    if (context === null) return { scheduled, at: 0 };
    const at = context.currentTime;
    try {
      for (const note of notes) {
        const oscillator = context.createOscillator();
        const gain = context.createGain();
        oscillator.type = 'sine';
        oscillator.frequency.setValueAtTime(note.hz, at);
        const start = at + note.start;
        const end = start + note.length;
        gain.gain.setValueAtTime(SILENT, start);
        gain.gain.linearRampToValueAtTime(volume, start + ATTACK);
        gain.gain.exponentialRampToValueAtTime(SILENT, end);
        oscillator.connect(gain);
        gain.connect(context.destination);
        oscillator.start(start);
        oscillator.stop(end);
        scheduled.push(oscillator);
      }
    } catch {
      // A closed or broken context plays nothing.
    }
    return { scheduled, at };
  }

  /** Whether the ringtone plays now. */
  get ringing(): boolean {
    return this.#ring !== null;
  }

  /** Rings now and every `RING_PERIOD_MS` until `stopRing`. A second call does nothing. */
  startRing(): void {
    if (this.#ring !== null) return;
    this.#ringOnce();
    this.#ring = this.#every(() => this.#ringOnce(), RING_PERIOD_MS);
  }

  /** Plays one ring, unless the last one has not ended on the audio clock. */
  #ringOnce(): void {
    const context = this.#audio();
    if (context === null || context.currentTime < this.#ringEnds) return;
    // The end comes from the clock reading that the notes start from: the
    // clock may move between two reads.
    const { scheduled, at } = this.#play(RING_NOTES, RING_VOLUME);
    this.#ringNotes = scheduled;
    if (scheduled.length > 0) this.#ringEnds = at + RING_SECONDS;
  }

  /**
   * Stops the ringtone at once. Web Audio keeps a note's scheduled start and
   * end, so the notes of the ring that plays now are stopped too: a note
   * that has not started yet never starts.
   */
  stopRing(): void {
    if (this.#ring === null) return;
    this.#cancel(this.#ring);
    this.#ring = null;
    const notes = this.#ringNotes;
    this.#ringNotes = [];
    this.#ringEnds = Number.NEGATIVE_INFINITY;
    const context = this.#context;
    if (context === null || context === undefined) return;
    // One clock reading for all notes, so they all stop at the same time.
    const now = context.currentTime;
    for (const note of notes) {
      try {
        note.stop(now);
      } catch {
        // A note of a closed context is silent already.
      }
    }
  }

  /**
   * Plays the tone of `change` at `now` (milliseconds), unless another tone
   * played less than `TONE_GAP_MS` before. Returns whether it played.
   */
  tone(change: 'join' | 'leave', now: number): boolean {
    if (now - this.#lastTone < TONE_GAP_MS) return false;
    this.#lastTone = now;
    this.#play(change === 'join' ? JOIN_NOTES : LEAVE_NOTES, TONE_VOLUME);
    return true;
  }
}
