import { act, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it } from 'vitest';

import { DaemonProvider } from '../../api';
import type { Schemas } from '../../api';
import { MockDaemon } from '../../test/mockDaemon';
import { MockRoom, bluetooth, hdmi, leAudio, sink, speakers } from '../../test/room';
import { setWidth } from '../../test/viewport';
import { Room } from '../Room';

let daemon: MockDaemon;
let room: MockRoom;
const user = userEvent.setup();

beforeEach(() => {
  window.location.hash = '#/room';
  daemon = new MockDaemon();
  room = new MockRoom(daemon);
  daemon.layout = { name: '2.1', based_on: '2.1', speakers: speakers('FL', 'FR', 'LFE') };
});

async function open() {
  const store = daemon.store();
  const view = render(
    <DaemonProvider store={store}>
      <Room />
    </DaemonProvider>,
  );
  await waitFor(() => {
    const { connection, layout, sinkList, zones } = store.getState();
    expect(connection.phase).toBe('live');
    for (const part of [layout, sinkList, zones]) expect(part).toBeDefined();
  });
  return view;
}

const wire = (...routes: Partial<Schemas['Route']>[]) => {
  daemon.topics.speakers = {
    ...daemon.topics.speakers,
    routing_mode: 'manual',
    routes: routes.map((r) => ({
      speaker_id: 'FL',
      sink_id: hdmi.id,
      channel: 0,
      trim_db: 0,
      delay_ms: 0,
      ...r,
    })),
  };
};
const row = (name: RegExp) => screen.getByRole('row', { name });
const button = (name: string | RegExp) => screen.getByRole('button', { name });
const last = (route: string) => room.sent.filter(([r]) => r === route).at(-1)?.[1];

describe('the speakers', () => {
  it('have their output, trim, delay and level', async () => {
    wire({ channel: 2, trim_db: -0.5, delay_ms: 3.1 }, { speaker_id: 'FR', channel: 1 });
    daemon.topics.transport.transport_state = 'Playing';
    await open();
    expect(row(/Front left/)).toHaveTextContent('This computer · HDMI, channel 3−0.5 dB3.1 msTest');
    const meter = within(row(/Front left/)).getByRole('meter', { name: 'Level of FL' });
    expect(meter).toHaveAttribute('aria-valuetext', 'Silent');
    act(() => {
      daemon.change('meters', {});
    });
    await waitFor(() => {
      expect(meter).toHaveAttribute('aria-valuetext', '−23.0 dB');
    });
    expect(row(/Subwoofer/)).toHaveTextContent('Not wired');
    expect(row(/Subwoofer/)).toHaveTextContent('—');
  });

  it('are said to be wired automatically', async () => {
    await open();
    expect(screen.getByText(/the speakers share This computer · HDMI/)).toBeInTheDocument();
    expect(row(/Front right/)).toHaveTextContent('This computer · HDMI, channel 2');
  });

  it('are picked on the plan or in the table', async () => {
    await open();
    await user.click(button('Front left, FL'));
    expect(row(/Front left/)).toHaveAttribute('data-selected');
    expect(screen.getByText('FL · 30° left · 1.0 m')).toBeInTheDocument();
    act(() => {
      button('Front right, FR').focus();
    });
    await user.keyboard('{Enter}');
    expect(button('Front right, FR')).toHaveAttribute('aria-pressed', 'true');
    expect(row(/Front left/)).not.toHaveAttribute('data-selected');
  });

  it('become a list on a phone, with the rest behind each row', async () => {
    setWidth(390);
    wire({ trim_db: -0.5 }, { speaker_id: 'FR', sink_id: 'cpal:gone' });
    await open();
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
    expect(button(/Front right, FR, Not found/)).toHaveTextContent('Not found · tap to fix');
    await user.click(button(/Front left, FL, This computer/));
    expect(screen.getByRole('form', { name: 'Wiring of Front left' })).toBeInTheDocument();
    expect(button('Test Front left')).toBeEnabled();
  });
});

describe('wiring', () => {
  const den = sink('snapcast:den', 'snapcast', 'den-pi (Snapcast)', 1, {
    codec: { selected: 'pcm', active: 'pcm', available: ['pcm', 'flac', 'opus'] },
  });

  it('moves one speaker to another output and writes the others down', async () => {
    room.sinks = [hdmi, den];
    room.change('POST /sinks/codec', () => ({ body: {} }));
    await open();
    await user.click(within(row(/Front right/)).getByRole('button', { name: /This computer/ }));
    const form = screen.getByRole('form', { name: 'Wiring of Front right' });
    expect(within(form).getByRole('combobox', { name: 'Channel' })).toHaveValue('1');
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Output' }), den.id);
    expect(within(form).queryByRole('combobox', { name: 'Channel' })).not.toBeInTheDocument();
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Sent as' }), 'opus');
    const trim = within(form).getByRole('textbox', { name: 'Trim' });
    await user.clear(trim);
    await user.type(trim, '-1,5{Enter}');
    await waitFor(() => {
      expect(form).not.toBeInTheDocument();
    });
    const flat = { trim_db: 0, delay_ms: 0 };
    expect(last('POST /routing')).toEqual({
      routes: [
        { speaker_id: 'FL', sink_id: hdmi.id, channel: 0, ...flat },
        { speaker_id: 'LFE', sink_id: hdmi.id, channel: 3, ...flat },
        { speaker_id: 'FR', sink_id: den.id, channel: 0, trim_db: -1.5, delay_ms: 0 },
      ],
    });
    expect(last('POST /sinks/codec')).toEqual({ sink_id: den.id, codec: 'opus' });
    await waitFor(() => {
      expect(row(/Front right/)).toHaveTextContent('Snapcast · den-pi−1.5 dB');
    });
  });

  it('offers the first channel no other speaker has', async () => {
    wire({}, { speaker_id: 'FR', channel: 2 });
    await open();
    await user.click(button('Fix Subwoofer'));
    await user.selectOptions(screen.getByRole('combobox', { name: 'Output' }), hdmi.id);
    const channel = screen.getByRole('combobox', { name: 'Channel' });
    expect(channel).toHaveValue('1');
    expect(within(channel).getByRole('option', { name: '3, also FR' })).toBeInTheDocument();
  });

  it('refuses a number out of range and says the range', async () => {
    await open();
    await user.click(within(row(/Front left/)).getByRole('button', { name: /This computer/ }));
    const delay = screen.getByRole('textbox', { name: 'Delay' });
    await user.clear(delay);
    await user.type(delay, '900');
    await user.click(button('Save wiring'));
    expect(delay).toHaveAccessibleDescription('0.0 to 500.0 ms');
    expect(delay).toHaveFocus();
    expect(last('POST /routing')).toBeUndefined();
  });

  it('names speakers that would fall silent, and lost outputs', async () => {
    wire({}, { speaker_id: 'FR', sink_id: 'cpal:gone', channel: 1 });
    await open();
    expect(row(/Front right/)).toHaveTextContent('Not found · gone');
    await user.click(within(row(/Front left/)).getByRole('button', { name: /This computer/ }));
    expect(screen.getByText(/The outputs of Front right aren’t found now/)).toBeInTheDocument();
    await user.click(button('Cancel'));
    await user.click(button('Fix Front right'));
    expect(screen.getByRole('option', { name: 'gone, not found' })).toBeInTheDocument();
    expect(button('Save wiring')).toBeDisabled();
  });

  it('shows why the daemon refused', async () => {
    await open();
    room.change('POST /routing', () => ({ status: 409, body: { error: 'HDMI is busy' } }));
    await user.click(within(row(/Front left/)).getByRole('button', { name: /This computer/ }));
    await user.click(button('Save wiring'));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      "Couldn't wire Front left: HDMI is busy",
    );
    expect(screen.getByRole('form')).toBeInTheDocument();
  });

  it('goes back to automatic only after asking', async () => {
    wire({});
    await open();
    await user.click(button('Wire automatically'));
    expect(screen.getByRole('alert')).toHaveTextContent('will be gone');
    expect(button('Cancel')).toHaveFocus();
    await user.click(button('Wire automatically'));
    await waitFor(() => {
      expect(last('POST /routing')).toEqual({ routes: [] });
    });
  });
});

describe('Bluetooth outputs', () => {
  const jbl = 'cpal:JBL';
  const routed = () => (last('POST /routing') as { routes: Schemas['Route'][] }).routes;

  it('are stereo zones, a little behind the room', async () => {
    room.sinks = [hdmi, bluetooth(jbl, 'JBL Flip')];
    await open();
    const zone = screen.getByRole('checkbox', { name: 'JBL Flip on' });
    expect(zone.closest('label')).toHaveTextContent('Bluetooth · 0.2 s behind');
  });

  it('say when they are LE Audio', async () => {
    room.sinks = [hdmi, leAudio('bluetooth:AA:BB:CC:00:00:01', 'Patio')];
    await open();
    const zone = screen.getByRole('checkbox', { name: 'Patio on' });
    expect(zone.closest('label')).toHaveTextContent('LE Audio · 0.1 s behind');
  });

  it('become one speaker only after agreeing to the delay', async () => {
    room.sinks = [hdmi, bluetooth(jbl, 'JBL Flip')];
    daemon.zones = [jbl];
    wire({}, { speaker_id: 'FR', channel: 1 });
    await open();
    await user.click(within(row(/Front right/)).getByRole('button', { name: /HDMI/ }));
    await user.selectOptions(screen.getByLabelText('Output'), jbl);
    expect(screen.queryByLabelText('Channel')).toBeNull();
    expect(screen.getByText(/adds about 200 ms to everything/)).toHaveTextContent(
      'Its sync can wander. Otherwise it plays a stereo mix of everything',
    );
    expect(button('Save wiring')).toBeDisabled();

    await user.click(screen.getByRole('checkbox', { name: 'Use it as one speaker' }));
    const delay = screen.getByLabelText('Bluetooth delay');
    await user.clear(delay);
    await user.type(delay, '180{Tab}');
    await user.click(button('Save wiring'));
    await waitFor(() => {
      expect(screen.queryByRole('form')).toBeNull();
    });
    expect(room.sent.map(([route]) => route)).toEqual(['POST /sinks/use', 'POST /routing']);
    expect(last('POST /sinks/use')).toEqual({
      sink_id: jbl,
      use_as: 'one_speaker',
      latency_ms: 180,
    });
    expect(routed().find((r) => r.speaker_id === 'FR')).toMatchObject({ sink_id: jbl, channel: 0 });
    expect(row(/Front right/)).toHaveTextContent('Bluetooth · JBL Flip');
    expect(screen.queryByRole('checkbox', { name: 'JBL Flip on' })).toBeNull();
  });

  it('carry one speaker only, and are a zone again when nothing is wired to them', async () => {
    room.sinks = [hdmi, bluetooth(jbl, 'JBL Flip', true)];
    wire({}, { speaker_id: 'FR', sink_id: jbl });
    await open();
    await user.click(within(row(/Front left/)).getByRole('button', { name: /HDMI/ }));
    expect(screen.getByRole('option', { name: /JBL Flip, plays Front right/ })).toBeDisabled();
    await user.click(button('Cancel'));

    await user.click(within(row(/Front right/)).getByRole('button', { name: /JBL/ }));
    expect(screen.queryByRole('checkbox', { name: 'Use it as one speaker' })).toBeNull();
    await user.selectOptions(screen.getByLabelText('Output'), hdmi.id);
    await user.click(button('Save wiring'));
    expect(await screen.findByRole('checkbox', { name: 'JBL Flip on' })).toBeInTheDocument();
    expect(last('POST /sinks/use')).toEqual({ sink_id: jbl, use_as: null });
  });

  it('stay a zone when the daemon refuses the wiring', async () => {
    room.sinks = [hdmi, bluetooth(jbl, 'JBL Flip')];
    wire({}, { speaker_id: 'FR', channel: 1 });
    room.change('POST /routing', () => ({ status: 409, body: { error: 'JBL is switched off' } }));
    await open();
    await user.click(within(row(/Front right/)).getByRole('button', { name: /HDMI/ }));
    await user.selectOptions(screen.getByLabelText('Output'), jbl);
    await user.click(screen.getByRole('checkbox', { name: 'Use it as one speaker' }));
    await user.click(button('Save wiring'));
    expect(await screen.findByText(/JBL is switched off/)).toBeInTheDocument();
    expect(last('POST /sinks/use')).toEqual({ sink_id: jbl, use_as: null });
  });

  it('with wiring from before they were told apart need a look', async () => {
    room.sinks = [hdmi, bluetooth(jbl, 'JBL Flip')];
    wire({}, { speaker_id: 'FR', sink_id: jbl });
    await open();
    expect(row(/Front right/)).toHaveTextContent('Plays a stereo mix');
  });
});

describe('the test tone', () => {
  it('plays on one speaker until it is stopped or the view is left', async () => {
    const view = await open();
    await user.click(button('Test Front left'));
    await user.click(
      await screen.findByRole('button', { name: 'Stop the test tone on Front left' }),
    );
    await user.click(await screen.findByRole('button', { name: 'Test Front right' }));
    await screen.findByRole('button', { name: 'Stop the test tone on Front right' });
    view.unmount();
    await waitFor(() => {
      expect(room.sent.map(([, body]) => body)).toEqual([
        { speaker_id: 'FL' },
        { speaker_id: null },
        { speaker_id: 'FR' },
        { speaker_id: null },
      ]);
    });
  });

  it('waits until the music is paused', async () => {
    daemon.topics.transport.transport_state = 'Playing';
    await open();
    await user.click(button('Test Front left'));
    expect(screen.getByRole('alert')).toHaveTextContent('Pause the music first');
    expect(room.sent).toEqual([]);
  });
});

describe('stereo zones', () => {
  const sonos = sink('dlna:RINCON_1', 'dlna', 'Kitchen (DLNA, stereo zone)', 2);

  it('turn on and off, and say how far behind they are', async () => {
    room.sinks = [hdmi, sonos];
    daemon.on('GET /dlna', () => ({
      body: { renderers: [{ id: sonos.id, name: 'Kitchen', latency_ms: 1800 }] },
    }));
    await open();
    expect(await screen.findByText('DLNA · 1.8 s behind')).toBeInTheDocument();
    const zone = screen.getByRole('checkbox', { name: 'Kitchen on' });
    expect(zone).not.toBeChecked();
    await user.click(zone);
    await waitFor(() => {
      expect(zone).toBeChecked();
    });
    await user.click(zone);
    await waitFor(() => {
      expect(last('POST /zones')).toEqual({ zones: [] });
    });
  });

  it('say when a Google Cast device was taken by something else', async () => {
    const den = sink('cast:den', 'cast', 'Den (Google Cast, stereo zone)', 2);
    room.sinks = [hdmi, den];
    daemon.on('GET /cast', () => ({
      body: { devices: [{ id: den.id, name: 'Den', latency_ms: 2800, state: 'taken_over' }] },
    }));
    await open();
    expect(await screen.findByText(/^Google Cast · 2\.8 s behind/)).toBeInTheDocument();
    expect(screen.getByText(/Something else plays on it/)).toBeInTheDocument();
  });

  it('keep one that is gone, so it can be turned off', async () => {
    daemon.zones = ['http:patio'];
    await open();
    const zone = await screen.findByRole('checkbox', { name: 'patio on' });
    expect(zone).toBeChecked();
    expect(screen.getByText('Not found')).toBeInTheDocument();
  });

  it('say what would show up when there are none', async () => {
    await open();
    expect(screen.getByText(/None found/)).toBeInTheDocument();
  });
});

describe('network speakers that ask for what they hear', () => {
  const listener = (id: string, mode: string, part: Partial<Schemas['Listener']> = {}) => ({
    id: `rtp:${id}`,
    name: id,
    mode,
    facing: 0,
    problem: null,
    ...part,
  });

  it('are apart from the room, headphones first', async () => {
    daemon.topics.sinks.listeners = [
      listener('Phone', 'binaural', { facing: 330 }),
      listener('Porch', 'stereo_zone', { problem: 'its output failed' }),
      listener('Attic', 'channel:FR'),
    ];
    await open();
    const headphones = screen.getByRole('region', { name: 'Headphones' });
    expect(within(headphones).getAllByRole('listitem')).toHaveLength(1);
    expect(headphones).toHaveTextContent('PhoneHeadphone mix, facing 30° left');
    const others = screen.getByRole('region', { name: 'Speakers that choose for themselves' });
    expect(others).toHaveTextContent('PorchStereo mix, facing the front · its output failed');
    expect(others).toHaveTextContent('AtticPlays Front right');
  });

  it('come and go by themselves, and a mix can’t be wired', async () => {
    // As the daemon describes one: two channels that no speaker can be wired to.
    const phone = sink('rtp:Phone', 'network_speaker', 'Phone (headphones)', 2, {
      capabilities: {
        discrete_channels: false,
        max_channels: 2,
        sample_rates: [48_000],
        stereo_zone: true,
      },
    });
    room.sinks = [hdmi, phone];
    await open();
    expect(screen.queryByRole('region', { name: 'Headphones' })).not.toBeInTheDocument();
    act(() => {
      daemon.change('sinks', { listeners: [listener('Phone', 'binaural')] });
    });
    expect(await screen.findByRole('region', { name: 'Headphones' })).toBeInTheDocument();
    await user.click(within(row(/Front left/)).getByRole('button', { name: /This computer/ }));
    expect(
      screen.getByRole('option', { name: 'Audio Ninja speaker · Phone, plays its own mix' }),
    ).toBeDisabled();
    expect(screen.queryByRole('checkbox', { name: 'Phone on' })).not.toBeInTheDocument();
  });
});

describe('the layout', () => {
  it('switches to a saved one and names what isn’t wired', async () => {
    room.save('Living room', ['FL', 'FR']);
    room.save('Desk', ['FL', 'FR', 'C']);
    await open();
    const choice = screen.getByRole('combobox', { name: 'Layout' });
    await screen.findByRole('option', { name: 'Desk' });
    expect(choice).toHaveDisplayValue('2.1');
    room.change('POST /layouts/desk/activate', () => ({
      body: { ...room.use('desk'), needs_wiring: ['C'] },
    }));
    await user.selectOptions(choice, 'Desk');
    expect(await screen.findByText('Not wired yet: Centre.')).toBeInTheDocument();
    await waitFor(() => {
      expect(choice).toHaveDisplayValue('Desk');
    });
    expect(row(/Centre/)).toBeInTheDocument();
  });

  it('is missing: leads to the editor', async () => {
    daemon.layout = null;
    await open();
    expect(screen.getByRole('heading', { name: 'No speakers yet' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Choose a layout' })).toHaveAttribute(
      'href',
      '#/room/edit',
    );
  });

  it('can’t be read: says why and tries again', async () => {
    daemon.on('GET /layout', () => ({ status: 500, body: { error: 'the disk is full' } }));
    const store = daemon.store();
    render(
      <DaemonProvider store={store}>
        <Room />
      </DaemonProvider>,
    );
    expect(await screen.findByText('the disk is full.')).toBeInTheDocument();
    daemon.on('GET /layout', () => ({ body: daemon.layout }));
    await user.click(button('Try again'));
    expect(await screen.findByRole('table')).toBeInTheDocument();
  });
});
