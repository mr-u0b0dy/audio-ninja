/** Calibration results for tests, and a mock daemon that measures when told to. */
import type { Schemas } from '../api/client';
import { idleRun } from './mockDaemon';
import type { MockDaemon } from './mockDaemon';

export function result(
  speaker_id: string,
  part: Partial<Schemas['CalibrationResult']> = {},
): Schemas['CalibrationResult'] {
  return {
    speaker_id,
    arrival_ms: 20,
    level_db: -30,
    delay_ms: 0,
    trim_db: 0,
    peq: [],
    snr_db: 55,
    bands: [],
    sweeps_used: 3,
    response: { freqs: [20, 60, 1000, 20_000], db: [-40, -24, -30, -36] },
    ...part,
  };
}

type Placement = Schemas['Placement'];

export const place = (
  speaker_id: string,
  part: Partial<Placement['speakers'][number]> = {},
): Placement['speakers'][number] => ({
  speaker_id,
  distance_m: null,
  azimuth: null,
  azimuth_within: null,
  problem: null,
  ...part,
});

/** Answers the calls that find where the speakers stand. What is found comes from `find`. */
export class MockPlacement {
  /** Calls and their bodies, such as `['measure', { place: 'right' }]`. */
  readonly calls: [string, unknown][] = [];
  private readonly daemon: MockDaemon;

  constructor(daemon: MockDaemon) {
    this.daemon = daemon;
    const answer = (what: string, change?: (body: unknown) => Partial<Placement>) => {
      daemon.on(`POST /placement/${what}`, (body) => {
        this.calls.push([what, body]);
        if (change) this.find(change(body));
        return { body: daemon.topics.placement };
      });
    };
    answer('known', (body) => ({ known: body as NonNullable<Placement['known']> }));
    answer('measure', (body) => ({
      place: (body as Schemas['PlacementMeasure']).place,
      run: {
        ...idleRun(),
        state: 'measuring',
        running: true,
        speakers: daemon.topics.placement.compared,
        current_speaker: daemon.topics.placement.compared[0] ?? null,
        step: 'noise',
      },
    }));
    answer('cancel', () => ({ run: { ...idleRun(), state: 'cancelled' } }));
    answer('apply', () => ({ can_undo: true }));
    answer('undo', () => ({ can_undo: false }));
  }

  find(part: Partial<Placement>): void {
    this.daemon.change('placement', part);
  }
}

/** Answers the calibration calls. A run goes on only through `step`, `finish` and `fail`. */
export class MockCalibration {
  /** Bodies of `POST /calibration/start`. */
  readonly started: Schemas['CalibrationRequest'][] = [];
  devices: Schemas['InputDeviceInfo'][] = ['UMIK-1', 'Webcam'].map((name, i) => ({
    id: `input_${i}`,
    name,
    device_type: 'microphone',
    max_channels: 2,
    available: true,
    noise_reduction: null,
  }));
  private readonly daemon: MockDaemon;

  constructor(daemon: MockDaemon) {
    this.daemon = daemon;
    daemon.on('GET /input/devices', () => ({ body: this.devices }));
    daemon.on('POST /calibration/start', (body) => {
      const request = body as Schemas['CalibrationRequest'];
      this.started.push(request);
      daemon.change('calibration', {
        state: 'measuring',
        running: true,
        progress: 0,
        speakers: request.speakers ?? [],
        current_speaker: request.speakers?.[0] ?? null,
        step: 'noise',
        sweep: null,
        mic: null,
        request,
        error: null,
        louder_db: null,
        warnings: [],
        results: [],
        applied: false,
      });
      return { status: 202, body: daemon.topics.calibration };
    });
    daemon.on('POST /calibration/cancel', () => {
      this.end({ state: 'cancelled' });
      return { body: daemon.topics.calibration };
    });
    daemon.on('POST /calibration/apply', () => {
      daemon.change('calibration', { applied: true });
      return { body: { mode: 'manual', routes: [] } };
    });
    daemon.on('GET /calibration/export', () => ({ text: 'devices:\n' }));
  }

  step(
    current_speaker: string,
    progress: number,
    part: Partial<Schemas['CalibrationStatus']> = { step: 'sweep', sweep: 1 },
  ): void {
    this.daemon.change('calibration', { current_speaker, progress, ...part });
  }

  finish(results: Schemas['CalibrationResult'][], warnings: string[] = []): void {
    this.end({ state: 'done', progress: 1, sample_rate: 48_000, results, warnings });
  }

  fail(error: string, louder_db: number | null = null): void {
    this.end({ state: 'failed', error, louder_db });
  }

  private end(part: Partial<Schemas['CalibrationStatus']>): void {
    this.daemon.change('calibration', {
      running: false,
      current_speaker: null,
      step: null,
      sweep: null,
      mic: null,
      ...part,
    });
  }
}
