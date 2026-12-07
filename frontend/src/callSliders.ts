// The call view's two sliders: the call volume (ADR-0055) and the microphone
// gain (ADR-0060). Each sends its newest value, one send at a time, so the
// value the viewer stops at is the last one the core hears and the profile
// saves. The page that holds the call view keeps one `CallSliders` for its
// life, so the queues outlive a view: a view that goes and comes back
// (another room and back) sends after the values the old view left waiting,
// never beside them. The view that shows now gets each outcome.
import { GainSender } from './callGain.ts';
import { LatestOnly } from './calls.ts';

/** What the view that shows now hears when a slider's newest send ends. */
export type SliderView = {
  volume: (failed: boolean) => void;
  gain: (failed: boolean) => void;
};

export class CallSliders {
  #volumeDraft: number | null = null;
  #gainDraft: number | null = null;
  #view: SliderView | null = null;
  readonly #volume: LatestOnly<number>;
  readonly #gain: GainSender<void>;

  /** `sendVolume` and `sendGain` send one value and reject when it fails. */
  constructor(sendVolume: (percent: number) => Promise<void>, sendGain: (gain: number) => Promise<void>) {
    this.#volume = new LatestOnly<number>(sendVolume, (failed) => {
      this.#volumeDraft = null;
      this.#view?.volume(failed);
    });
    this.#gain = new GainSender<void>(
      sendGain,
      () => {},
      (failed) => {
        this.#gainDraft = null;
        this.#view?.gain(failed);
      }
    );
  }

  /** The volume chosen whose send has not ended yet, or null. */
  get volumeDraft(): number | null {
    return this.#volumeDraft;
  }

  /** The gain chosen whose send has not ended yet, or null. */
  get gainDraft(): number | null {
    return this.#gainDraft;
  }

  /** Chooses `percent`: it goes now, or after the send that waits. */
  setVolume(percent: number): void {
    this.#volumeDraft = percent;
    this.#volume.set(percent);
  }

  /** Chooses `gain`: it goes now, or after the send that waits. */
  setGain(gain: number): void {
    this.#gainDraft = gain;
    this.#gain.set(gain);
  }

  /**
   * `view` hears the outcomes from now on, in place of the view before it.
   * The returned function lets go, unless another view came since.
   */
  attach(view: SliderView): () => void {
    this.#view = view;
    return () => {
      if (this.#view === view) this.#view = null;
    };
  }

  /**
   * A session change: values not sent yet are dropped, a send that waits is
   * disowned, and the view shows the call's own values again. Nothing waiting
   * from the old session can reach the next one.
   */
  clear(): void {
    this.#volume.clear();
    this.#gain.clear();
    this.#volumeDraft = null;
    this.#gainDraft = null;
    this.#view?.volume(false);
    this.#view?.gain(false);
  }
}
