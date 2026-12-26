import { render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it } from 'vitest';

import { App } from '../App';
import { DaemonProvider } from '../api';
import { MockDaemon } from '../test/mockDaemon';
import { MockRoom, hdmi, presets, sink } from '../test/room';
import { ThemeProvider } from '../theme/ThemeProvider';

const stereo = sink('cpal:Built-in', 'local_device', 'Built-in', 2);
let daemon: MockDaemon;
let room: MockRoom;
const user = userEvent.setup();

beforeEach(() => {
  window.localStorage.clear();
  window.location.hash = '';
  daemon = new MockDaemon();
  room = new MockRoom(daemon);
  room.sinks = [hdmi, stereo];
  daemon.layout = null;
  room.change('POST /sinks/default', (body) => {
    const { sink_id } = body as { sink_id: string };
    daemon.change('sinks', { default_sink: sink_id });
    return { body: { default_sink: sink_id } };
  });
  room.change('POST /layout', (body) => {
    const preset = presets().presets.find((p) => p.id === (body as { preset: string }).preset);
    if (!preset) return { status: 400, body: { error: 'no such preset' } };
    daemon.layout = { name: preset.name, based_on: preset.id, speakers: preset.speakers };
    return { body: daemon.layout };
  });
});

function open(connection = {}) {
  const store = daemon.store(connection);
  render(
    <ThemeProvider>
      <DaemonProvider store={store}>
        <App />
      </DaemonProvider>
    </ThemeProvider>,
  );
  return store;
}
const button = (name: string | RegExp) => screen.getByRole('button', { name });
const heading = (name: string) => screen.findByRole('heading', { level: 1, name });

describe('the first setup', () => {
  it('goes from the outputs to a tone on each speaker to playing', async () => {
    open();
    await heading('Where should the sound come out?');
    expect(await screen.findByRole('radio', { name: /HDMI/ })).toBeChecked();
    expect(screen.getByRole('radio', { name: /Built-in/ })).toHaveAccessibleName('Built-in Stereo');
    expect(screen.getByText('5.1 on HDMI · you can change this any time')).toBeInTheDocument();
    expect(screen.getByText('2 Speakers')).toHaveAttribute('aria-current', 'step');

    await user.click(button('Continue with 5.1'));
    await heading('Does the sound come from the right place?');
    expect(room.sent).toEqual([
      ['POST /layout', { preset: '5.1' }],
      ['POST /routing', { routes: [] }],
    ]);
    const list = await screen.findByRole('list', { name: 'Your speakers' });
    expect(within(list).getAllByRole('listitem')).toHaveLength(6);
    await user.click(button('Test Front left'));
    await user.click(await screen.findByRole('button', { name: 'Stop Front left' }));
    expect(await screen.findByRole('button', { name: 'Test Front left' })).toBeEnabled();
    expect(room.sent.slice(2)).toEqual([
      ['POST /routing/test-tone', { speaker_id: 'FL' }],
      ['POST /routing/test-tone', { speaker_id: null }],
    ]);
    // Calibrate isn't built yet, so nothing here leads to it.
    expect(screen.queryByRole('link', { name: /Calibrate/ })).not.toBeInTheDocument();

    await user.click(screen.getByRole('link', { name: 'Continue' }));
    await heading('Your speakers are ready');
    await user.click(screen.getByRole('link', { name: 'Open Sources' }));
    expect(await screen.findByRole('navigation', { name: 'Views' })).toBeInTheDocument();
  });

  it('takes another output and another layout', async () => {
    room.sinks = [hdmi, stereo];
    open();
    await user.click(await screen.findByRole('button', { name: 'Choose another layout' }));
    const layouts = screen.getByRole('combobox', { name: 'Layout' });
    expect(
      within(layouts)
        .getAllByRole('option')
        .map((o) => o.textContent),
    ).toEqual(['Stereo, 2 speakers', '2.1, 3 speakers', '5.1, 6 speakers']);
    await user.selectOptions(layouts, '2.1');
    expect(button('Continue with 2.1')).toBeEnabled();
    await user.click(screen.getByRole('radio', { name: /Built-in/ }));
    await user.click(button('Continue with Stereo'));
    await heading('Does the sound come from the right place?');
    expect(room.sent.slice(0, 2)).toEqual([
      ['POST /sinks/default', { sink_id: stereo.id }],
      ['POST /layout', { preset: 'stereo' }],
    ]);
  });

  it('wires network speakers, and swaps two that are the wrong way round', async () => {
    const left = sink('snapcast:a', 'snapcast', 'shelf (Snapcast)', 1);
    const right = sink('snapcast:b', 'snapcast', 'desk (Snapcast)', 1);
    room.sinks = [left, right];
    daemon.topics.sinks = { default_sink: null, active: [] };
    open();
    expect(await screen.findByRole('radio', { name: /2 network speakers/ })).toBeChecked();
    await user.click(button('Continue with Stereo'));
    const where = await screen.findByRole('combobox', { name: 'Where Front left plays' });
    expect(where).toHaveDisplayValue('shelf · Snapcast');
    await user.selectOptions(where, 'desk · Snapcast');
    await waitFor(() => {
      expect(where).toHaveDisplayValue('desk · Snapcast');
    });
    expect(screen.getByRole('combobox', { name: 'Where Front right plays' })).toHaveDisplayValue(
      'shelf · Snapcast',
    );
  });

  it('stops the tone of whoever leaves', async () => {
    open();
    await user.click(await screen.findByRole('button', { name: 'Continue with 5.1' }));
    await user.click(await screen.findByRole('button', { name: 'Test Front left' }));
    await screen.findByRole('button', { name: 'Stop Front left' });
    await user.click(screen.getByRole('link', { name: 'Continue' }));
    await heading('Your speakers are ready');
    await waitFor(() => {
      expect(room.sent.at(-1)).toEqual(['POST /routing/test-tone', { speaker_id: null }]);
    });
  });

  it('says why a choice did not work, and stays', async () => {
    room.change('POST /layout', () => ({ status: 409, body: { error: 'HDMI is in use' } }));
    open();
    await user.click(await screen.findByRole('button', { name: 'Continue with 5.1' }));
    expect(await screen.findByRole('alert')).toHaveTextContent(
      "Couldn't set up the speakers: HDMI is in use",
    );
    await heading('Where should the sound come out?');
  });

  it('says when there is nothing to play on, and looks again', async () => {
    room.sinks = [];
    open();
    expect(
      await screen.findByRole('heading', { name: 'Nothing to play on yet' }),
    ).toBeInTheDocument();
    room.sinks = [stereo];
    await user.click(button('Look again'));
    expect(await screen.findByRole('button', { name: 'Continue with Stereo' })).toBeEnabled();
  });

  it('says why it cannot read the layouts, and tries again', async () => {
    daemon.on('GET /layouts/presets', () => ({ status: 500, body: { error: 'out of memory' } }));
    open();
    expect(
      await screen.findByRole('heading', { name: "Can't read what is connected" }),
    ).toBeInTheDocument();
    daemon.on('GET /layouts/presets', () => ({ body: presets() }));
    await user.click(button('Try again'));
    expect(await screen.findByRole('button', { name: 'Continue with 5.1' })).toBeEnabled();
  });

  it('pairs first where the daemon wants its code', async () => {
    daemon.token = 's3cret';
    window.location.hash = '#/first-run';
    open({ address: 'http://192.168.1.20:8080' });
    expect(await screen.findByRole('alert')).toHaveTextContent('192.168.1.20 needs its code.');
    expect(screen.getByText('1 Connect')).toHaveAttribute('aria-current', 'step');
    await user.type(screen.getByRole('textbox', { name: 'Code' }), 's3cret{Enter}');
    await heading('Where should the sound come out?');
  });

  it('can be opened again from Settings', async () => {
    window.location.hash = '#/settings';
    daemon.layout = {
      name: '5.1',
      speakers: presets().presets.find((p) => p.id === '5.1')?.speakers ?? [],
    };
    open();
    await user.click(await screen.findByRole('link', { name: 'Set up the speakers again' }));
    await heading('Where should the sound come out?');
    expect(await screen.findByText(/This replaces the speakers/)).toBeInTheDocument();
  });
});
