import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it } from 'vitest';

import { DaemonProvider } from '../../api';
import type { Schemas } from '../../api';
import { MockDaemon } from '../../test/mockDaemon';
import { Sound } from '../Sound';

let daemon: MockDaemon;
const user = userEvent.setup();

beforeEach(() => {
  daemon = new MockDaemon();
  daemon.topics.config.processing.volume_db = -20;
});

async function open() {
  const store = daemon.store();
  render(
    <DaemonProvider store={store}>
      <Sound />
    </DaemonProvider>,
  );
  await waitFor(() => {
    expect(store.getState().queue).toBeDefined();
  });
}
const settings = () => daemon.topics.config.processing;
const radio = (name: string) => screen.getByRole('radio', { name });
const box = (name: string) => screen.getByRole('checkbox', { name });
const choice = (name: string) => screen.getByRole('combobox', { name });
const slider = (name: string) => screen.getByRole('slider', { name });
const slide = (name: string, value: number) =>
  fireEvent.change(slider(name), { target: { value: String(value) } });

describe('the listening mode', () => {
  it('sets loudness and compression and leaves the rest', async () => {
    await open();
    expect(radio('Music')).toBeChecked();
    expect(screen.getByText(/nothing is levelled or compressed/)).toBeInTheDocument();
    await user.click(radio('Movie'));
    await waitFor(() => {
      expect(settings()).toMatchObject({ loudness: 'television', drc: 'cinema', volume_db: -20 });
    });
    expect(radio('Movie')).toBeChecked();
    expect(slider('Target')).toHaveAttribute('aria-valuetext', '−23 LUFS');
    expect(choice('Compression')).toHaveValue('cinema');
  });

  it('becomes Custom when a step is changed', async () => {
    daemon.topics.config.processing.loudness = 'television';
    daemon.topics.config.processing.drc = 'cinema';
    await open();
    expect(radio('Custom')).toBeDisabled();
    slide('Target', -18);
    expect(radio('Custom')).toBeChecked();
    await waitFor(() => {
      expect(settings().loudness).toEqual({ custom: { lufs: -18 } });
    });
  });
});

describe('the steps', () => {
  it('are in the engine’s order', async () => {
    await open();
    expect(screen.getAllByRole('heading', { level: 3 }).map((h) => h.textContent)).toEqual([
      'Mix',
      'Loudness',
      'Tone',
      'Spread',
      'Output',
      'Room correction',
    ]);
  });

  it('change one setting each', async () => {
    await open();
    await user.selectOptions(choice('Stereo sources'), 'Fill the room');
    slide('Headroom', -6);
    await user.click(box('Same loudness for every title'));
    await user.click(box('Headphones mode'));
    await waitFor(() => {
      expect(settings()).toMatchObject({
        loudness: 'television',
        drc: null,
        headroom_db: 6,
        binaural: true,
        ears: 'measured',
        volume_db: -20,
        spread: 'fill',
      });
    });
    expect(choice('Stereo sources')).toBeDisabled();
    expect(screen.getByText(/speakers too. Turn it off/)).toBeInTheDocument();
  });

  it('show a value the slider can’t reach as it is', async () => {
    daemon.topics.config.processing.headroom_db = 0.5;
    await open();
    expect(slider('Headroom')).toHaveAttribute('aria-valuetext', '−0.5 dB');
  });

  it('go back to the defaults, but not the volume', async () => {
    daemon.topics.config.processing.spread = 'fill';
    daemon.topics.config.processing.drc = 'speech';
    await open();
    await user.click(screen.getByRole('button', { name: 'Reset to defaults' }));
    await waitFor(() => {
      expect(settings()).toMatchObject({ drc: null, spread: 'front', volume_db: -20 });
    });
    expect(screen.getByRole('button', { name: 'Reset to defaults' })).toBeDisabled();
  });

  it('say what the room correction does, and lead to Calibrate', async () => {
    await open();
    expect(screen.getByText('Not set')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Calibrate' })).toHaveAttribute('href', '#/calibrate');
    const route = { sink_id: 'null:2', channel: 0, trim_db: 0 };
    act(() => {
      daemon.change('speakers', { routes: [{ ...route, speaker_id: 'FR', delay_ms: 2 }] });
    });
    expect(screen.getByText('Delays for 1 of 2 speakers.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Recalibrate' })).toBeInTheDocument();
  });
});

describe('the tone', () => {
  const tone = () => settings().tone;

  it('goes up and down with each slider', async () => {
    await open();
    expect(screen.getByText('Flat')).toBeInTheDocument();
    slide('Bass', 4);
    slide('Treble', -2);
    await user.click(screen.getByText('Equalizer'));
    slide('1 kHz', 3);
    await waitFor(() => {
      expect(tone()).toEqual({
        enabled: true,
        bass_db: 4,
        treble_db: -2,
        equalizer_db: [0, 0, 0, 0, 0, 3, 0, 0, 0, 0],
      });
    });
    expect(slider('Bass')).toHaveAttribute('aria-valuetext', '+4 dB');
    expect(slider('Treble')).toHaveAttribute('aria-valuetext', '−2 dB');
    expect(screen.getByText('Bass +4 dB, treble −2 dB, equalizer')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Set all to 0' }));
    await waitFor(() => {
      expect(tone()).toMatchObject({ bass_db: 0, treble_db: 0 });
    });
    expect(tone()?.equalizer_db?.some((db) => db !== 0)).toBe(false);
  });

  it('goes off and on again as it was, and on with a slider', async () => {
    await open();
    slide('Bass', 4);
    await user.click(box('Tone controls on'));
    await waitFor(() => {
      expect(tone()).toMatchObject({ enabled: false, bass_db: 4 });
    });
    expect(screen.getByText('Off', { selector: 'p' })).toBeInTheDocument();
    expect(screen.getByText(/Turned on: Bass \+4 dB\./)).toBeInTheDocument();
    slide('Bass', 5);
    await waitFor(() => {
      expect(tone()).toMatchObject({ enabled: true, bass_db: 5 });
    });
  });

  it('goes back to flat with the defaults', async () => {
    daemon.topics.config.processing.tone = { enabled: false, bass_db: 0, treble_db: 0 };
    await open();
    await user.click(screen.getByRole('button', { name: 'Reset to defaults' }));
    await waitFor(() => {
      expect(tone()?.enabled).toBe(true);
    });
  });

  it('isn’t offered by a daemon that doesn’t have it', async () => {
    delete daemon.topics.config.processing.tone;
    await open();
    expect(screen.queryByRole('slider', { name: 'Bass' })).not.toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'Tone' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Reset to defaults' })).toBeDisabled();
  });
});

describe('whose ears headphones play for', () => {
  const own = { name: 'SADIE II, D1', license: '', directions: 2100, lowest: -81, highest: 90 };
  const file = (name: string) => new File(['HDF'], name);

  it('are measured ones unless told otherwise', async () => {
    await open();
    expect(choice('Ears for headphones')).toHaveValue('measured');
    expect(screen.getByText(/Front, back and above sound different/)).toHaveTextContent('710');
    expect(screen.queryByRole('option', { name: /Your own/ })).not.toBeInTheDocument();
    await user.selectOptions(choice('Ears for headphones'), 'Simple model');
    await waitFor(() => {
      expect(settings().ears).toBe('model');
    });
    expect(screen.getByText(/Left and right only/)).toBeInTheDocument();
  });

  it('can be your own, from a file', async () => {
    let sent: URLSearchParams | undefined;
    daemon.on('POST /processing/ears', (_, url) => {
      sent = url?.searchParams;
      const { processing } = daemon.topics.config;
      const now = { measured: { ...own, name: 'KEMAR' }, own };
      daemon.change('config', { processing: { ...processing, ears: 'own' }, ears: now });
      return { body: now };
    });
    await open();
    await user.upload(screen.getByLabelText('SOFA file'), file('D1 & co.sofa'));
    await waitFor(() => {
      expect(choice('Ears for headphones')).toHaveValue('own');
    });
    expect(sent?.get('name')).toBe('D1 & co.sofa');
    expect(screen.getByRole('option', { name: 'Your own: SADIE II, D1' })).toBeInTheDocument();
    // The defaults are about the sound, not about whose ears these are.
    expect(screen.getByRole('button', { name: 'Reset to defaults' })).toBeDisabled();
  });

  it('say why a file can’t be used, and stay as they were', async () => {
    daemon.on('POST /processing/ears', () => ({
      status: 422,
      body: { error: 'this isn’t an HDF5 file' },
    }));
    await open();
    await user.upload(screen.getByLabelText('SOFA file'), file('song.sofa'));
    expect(await screen.findByText(/Couldn.t use song.sofa: this isn.t an HDF5/)).toBeVisible();
    expect(choice('Ears for headphones')).toHaveValue('measured');
    expect(screen.getByRole('button', { name: 'Load your own' })).toBeEnabled();
  });

  it('aren’t offered by a daemon that doesn’t have them', async () => {
    delete daemon.topics.config.ears;
    await open();
    expect(screen.queryByLabelText('Ears for headphones')).not.toBeInTheDocument();
  });
});

describe('the mixes of an IAMF file', () => {
  const iamf: Schemas['IamfInfo'] = {
    layout: '5.1',
    mix_presentation_id: 11,
    loudness_lkfs: -17,
    mix_presentations: [
      { id: 11, names: [{ language: 'en-us', name: 'Main' }] },
      { id: 12, names: [{ language: 'en-us', name: 'Commentary' }] },
    ],
  };

  it('are chosen without losing the place', async () => {
    const sent: unknown[] = [];
    daemon.on('POST /transport/load-file', (body) => {
      sent.push(body);
      daemon.change('transport', {
        transport_state: 'Stopped',
        iamf: { ...iamf, mix_presentation_id: 12 },
      });
      return { body: {} };
    });
    daemon.on('POST /transport/seek', (body) => {
      sent.push(body);
      return { body: {} };
    });
    Object.assign(daemon.topics.transport, { file: '/a.iamf', transport_state: 'Playing', iamf });
    daemon.topics.position.position = 96_000;
    await open();
    expect(choice('IAMF mix')).toHaveValue('11');
    expect(screen.getByText(/gives its loudness as −17.0 LUFS/)).toBeInTheDocument();
    await user.selectOptions(choice('IAMF mix'), 'Commentary');
    await waitFor(() => {
      expect(daemon.topics.transport.transport_state).toBe('Playing');
    });
    expect(sent).toEqual([{ file_path: '/a.iamf', mix_presentation_id: 12 }, { position: 96_000 }]);
    expect(choice('IAMF mix')).toHaveValue('12');
  });

  it('aren’t offered for anything else', async () => {
    daemon.topics.transport.file = '/a.flac';
    await open();
    expect(screen.queryByRole('combobox', { name: 'IAMF mix' })).not.toBeInTheDocument();
    expect(screen.getByText(/This file has one mix/)).toBeInTheDocument();
  });
});

describe('room noise', () => {
  beforeEach(() => {
    daemon.on('GET /input/devices', () => ({
      body: [{ name: 'USB Mic', device_type: 'microphone', available: true }],
    }));
  });

  it('is off until it is turned on, and then says what it hears', async () => {
    await open();
    expect(box('Keep it audible over room noise')).not.toBeChecked();
    expect(screen.queryByRole('combobox', { name: 'Microphone' })).not.toBeInTheDocument();
    daemon.roomNoise.status = {
      ...daemon.roomNoise.status,
      state: 'listening',
      noise_risen_db: 12,
      music_above_noise_db: 2,
      boost_db: 4,
    };
    await user.click(box('Keep it audible over room noise'));
    expect(daemon.roomNoise.enabled).toBe(true);
    expect(await screen.findByText('12 dB above the quietest')).toBeInTheDocument();
    expect(screen.getByText('4.0 dB louder')).toBeInTheDocument();
  });

  it('takes a microphone, what gets louder and by how much', async () => {
    daemon.roomNoise.enabled = true;
    await open();
    await user.selectOptions(choice('Microphone'), 'USB Mic');
    await user.selectOptions(choice('What gets louder'), 'Only voices');
    slide('At most', 9);
    await waitFor(() => {
      expect(daemon.roomNoise).toMatchObject({
        input_device: 'USB Mic',
        lift: 'voices',
        most_db: 9,
      });
    });
    expect(slider('At most')).toHaveAttribute('aria-valuetext', '9 dB louder');
  });

  it('says why it can’t listen, or be changed', async () => {
    daemon.roomNoise.enabled = true;
    daemon.roomNoise.status.state = 'unavailable';
    daemon.roomNoise.status.problem = 'no microphone found';
    await open();
    expect(screen.getByText('It can’t do this now: no microphone found.')).toBeInTheDocument();
    daemon.on('POST /room-noise', () => ({ status: 404, body: { error: 'no input' } }));
    await user.selectOptions(choice('Microphone'), 'USB Mic');
    expect(await screen.findByRole('alert')).toHaveTextContent('no input');
    await waitFor(() => {
      expect(choice('Microphone')).toHaveValue('');
    });
  });

  it('isn’t there with an older daemon', async () => {
    daemon.on('GET /room-noise', () => ({ status: 404, body: { error: 'not found' } }));
    await open();
    expect(screen.queryByRole('heading', { name: 'Room noise' })).not.toBeInTheDocument();
  });
});

describe('a hum at the seat', () => {
  let hum: Schemas['AntiNoise'];

  beforeEach(() => {
    hum = {
      available: true,
      unavailable: null,
      enabled: false,
      status: {
        state: 'off',
        problem: null,
        stopped: null,
        listening_to: null,
        tones: [],
        speakers: [],
      },
    };
    daemon.on('GET /input/devices', () => ({
      body: [{ name: 'USB Mic', device_type: 'microphone', available: true }],
    }));
    daemon.on('GET /anti-noise', () => ({ body: hum }));
    daemon.on('POST /anti-noise', (body) => {
      hum = { ...hum, ...(body as Partial<Schemas['AntiNoise']>) };
      return { body: hum };
    });
  });

  it('isn’t there in the usual builds', async () => {
    hum.available = false;
    await open();
    await screen.findByRole('heading', { name: 'Room noise' });
    expect(screen.queryByRole('heading', { name: /^Hum at/ })).not.toBeInTheDocument();
  });

  it('is off, says its limits, and then how much quieter it is', async () => {
    await open();
    const name = 'Play the opposite of a steady low hum';
    const on = await screen.findByRole('checkbox', { name });
    expect(on).not.toBeChecked();
    expect(on).toHaveAccessibleDescription(/louder elsewhere in the room/);
    await screen.findByRole('option', { name: 'USB Mic' });
    await user.selectOptions(choice('Microphone at your seat'), 'USB Mic');
    await waitFor(() => {
      expect(hum.input_device).toBe('USB Mic');
      expect(on).toBeEnabled();
    });
    hum.status = {
      ...hum.status,
      state: 'cancelling',
      tones: [{ hz: 60, quieter_db: 18 }],
      speakers: ['Sub'],
    };
    await user.click(on);
    expect(await screen.findByText('60 Hz 18 dB quieter')).toBeInTheDocument();
    expect(screen.getByText('Playing its opposite on Sub')).toBeInTheDocument();
  });

  it('can be tried again after it gave up', async () => {
    hum.enabled = true;
    hum.status.state = 'gave_up';
    hum.status.stopped = 'the hum got louder while it played';
    await open();
    expect(
      await screen.findByText('It stopped last because the hum got louder while it played.'),
    ).toBeInTheDocument();
    const before = daemon.requests.filter((r) => r === 'POST /anti-noise').length;
    await user.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      const after = daemon.requests.filter((r) => r === 'POST /anti-noise').length;
      expect(after).toBe(before + 1);
    });
  });
});

describe('the peak', () => {
  it('is a dash until something plays', async () => {
    await open();
    const level = screen.getByRole('region', { name: 'Live level' });
    expect(level).toHaveTextContent('Peak—Nothing is playing.');
    act(() => {
      daemon.change('transport', { transport_state: 'Playing' });
    });
    act(() => {
      daemon.change('meters', {});
    });
    await waitFor(() => {
      expect(level).toHaveTextContent('−20.0 dBFS');
    });
  });
});

describe('when it can’t be changed', () => {
  it('says why and shows what the daemon has', async () => {
    await open();
    daemon.on('POST /processing', () => ({ status: 400, body: { error: 'out of range' } }));
    await user.click(radio('Night'));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      "Couldn't change the sound: out of range",
    );
    expect(radio('Music')).toBeChecked();
  });

  it('is off while the daemon is away', async () => {
    await open();
    act(() => {
      daemon.up = false;
      daemon.drop();
    });
    expect(radio('Movie')).toBeDisabled();
    expect(slider('Headroom')).toBeDisabled();
    expect(box('Headphones mode')).toBeDisabled();
  });
});
