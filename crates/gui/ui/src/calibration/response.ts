/** What a speaker's response looks like, before and after its correction. No React. */
import type { Result } from './run';

type Band = Result['peq'][number];

/** The gain of one EQ band at `freq`, in dB: the RBJ peaking filter the engine runs. */
export function bandGain({ freq_hz = 0, gain_db = 0, q = 1 }: Band, freq: number, rate: number) {
  const a = 10 ** (gain_db / 40);
  const centre = (2 * Math.PI * freq_hz) / rate;
  const alpha = Math.sin(centre) / (2 * q);
  const w = (2 * Math.PI * freq) / rate;
  const power = (c0: number, c1: number, c2: number) => {
    const re = c0 + c1 * Math.cos(w) + c2 * Math.cos(2 * w);
    const im = c1 * Math.sin(w) + c2 * Math.sin(2 * w);
    return re * re + im * im;
  };
  const middle = -2 * Math.cos(centre);
  return (
    10 *
    Math.log10(
      power(1 + alpha * a, middle, 1 - alpha * a) / power(1 + alpha / a, middle, 1 - alpha / a),
    )
  );
}

export interface Point {
  freq: number;
  /** As measured and with the EQ, against the speaker's own level. */
  before: number;
  after: number;
}

/** Delay and trim move a curve but don't change its shape, so only the EQ counts here. */
export function responseOf({ response, level_db, peq }: Result, rate: number): Point[] {
  const { freqs = [], db = [] } = response;
  return freqs.flatMap((freq, i) => {
    const measured = db[i];
    if (measured === undefined) return [];
    const before = measured - level_db;
    return [{ freq, before, after: peq.reduce((sum, b) => sum + bandGain(b, freq, rate), before) }];
  });
}

/** The plot: 20 Hz to 20 kHz on a log scale, and this much level. */
export const PLOT = { width: 520, height: 200, top: 18, bottom: -24 } as const;

export const xOf = (freq: number): number => (Math.log10(freq / 20) / 3) * PLOT.width;
export function yOf(db: number): number {
  const { top, bottom, height } = PLOT;
  return ((top - Math.min(top, Math.max(bottom, db))) / (top - bottom)) * height;
}

/** An SVG path through `points`, from 20 Hz to 20 kHz. */
export function pathOf(points: readonly Point[], which: 'before' | 'after'): string {
  return points
    .filter(({ freq }) => freq >= 20 && freq <= 20_000)
    .map((p, i) => `${i === 0 ? 'M' : 'L'}${xOf(p.freq).toFixed(1)} ${yOf(p[which]).toFixed(1)}`)
    .join('');
}
