import { act, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { DaemonProvider } from '../../api';
import type { Answer, DaemonConnection, Schemas } from '../../api';
import { MockDaemon } from '../../test/mockDaemon';
import { MockRoom, hdmi, sink } from '../../test/room';
import { ThemeProvider } from '../../theme/ThemeProvider';
import { Settings } from '../Settings';

type Library = Answer<'/library/folders', 'get'>;
const stereo = sink('cpal:Built-in', 'local_device', 'Built-in', 2);
const dlna: Schemas['Receiver'] = {
  id: 'dlna',
  label: 'DLNA / UPnP',
  enabled: false,
  state: 'off',
  name: 'Living room',
  port: 49210,
};

let daemon: MockDaemon;
let room: MockRoom;
let library: Library;
const user = userEvent.setup();

beforeEach(() => {
  window.localStorage.clear();
  window.location.hash = '#/settings';
  daemon = new MockDaemon();
  room = new MockRoom(daemon);
  room.sinks = [hdmi, stereo];
  library = {
    folders: [{ id: 'music', name: 'Music', path: '/home/me/Music', available: true }],
    uploads: {
      enabled: true,
      available: true,
      path: '/home/me/uploads',
      max_file_mb: 500,
      max_total_mb: 5000,
      keep_days: 30,
      files: 3,
      used_bytes: 1.24e9,
      extensions: ['flac'],
    },
    index: { scanning: false, tracks: 812 },
  };
  daemon.topics.receivers = { policy: 'last_wins', active: null, receivers: [dlna] };
  daemon.on('GET /input/devices', () => ({ body: [] }));
  daemon.on('GET /library/folders', () => ({ body: library }));
});

function open(connection: Partial<DaemonConnection> = {}) {
  const store = daemon.store(connection);
  render(
    <ThemeProvider>
      <DaemonProvider store={store}>
        <Settings />
      </DaemonProvider>
    </ThemeProvider>,
  );
  return store;
}
const section = async (name: string) => within(await screen.findByRole('region', { name }));

describe('Phones and other computers', () => {
  const title = 'Phones and other computers';

  it('says that only this computer has control, and how to change that', async () => {
    open();
    const access = await section(title);
    expect(
      await access.findByText('Only the computer it runs on can control Audio Ninja.'),
    ).toBeInTheDocument();
    expect(access.getByText(/--bind 0.0.0.0/)).toBeInTheDocument();
    // Nobody needs the code then.
    expect(access.queryByRole('button')).not.toBeInTheDocument();
  });

  const reachable = () => {
    daemon.on('GET /dlna', () => ({
      body: { enabled: true, network_reachable: true, renderers: [] },
    }));
  };

  it('knows from the daemon that others can get in, and where their code is', async () => {
    reachable();
    open();
    const access = await section(title);
    expect(
      await access.findByText(/Phones and computers on this network can control/),
    ).toBeInTheDocument();
    // One from before the QR code, which tells the app nothing.
    await user.click(access.getByRole('button', { name: 'Show the code' }));
    expect(await access.findByText(/audio-ninja token show/)).toBeInTheDocument();
    expect(access.queryByRole('img')).not.toBeInTheDocument();
  });

  it('shows the code to scan and to type, once someone asks', async () => {
    reachable();
    daemon.on('GET /auth/pairing', () => ({
      body: {
        open: true,
        addresses: ['http://192.168.1.20:8080', 'http://10.0.0.5:8080'],
        token: 's3cret',
      },
    }));
    open();
    const access = await section(title);
    const show = await access.findByRole('button', { name: 'Show the code' });
    expect(daemon.requests).not.toContain('GET /auth/pairing');
    await user.click(show);
    expect(await access.findByText('s3cret')).toBeInTheDocument();
    expect(access.getByRole('img', { name: 'QR code for the Android app' })).toBeInTheDocument();
    expect(access.getByText('http://10.0.0.5:8080')).toBeInTheDocument();
  });

  it('shows and copies the code this device has', async () => {
    const write = vi.spyOn(navigator.clipboard, 'writeText');
    daemon.token = 's3cret';
    open({ address: 'http://192.168.1.20:8080', token: 's3cret' });
    const access = await section(title);
    expect(access.queryByText('s3cret')).not.toBeInTheDocument();
    await user.click(await access.findByRole('button', { name: 'Show the code' }));
    await user.click(await access.findByRole('button', { name: 'Copy code' }));
    expect(write).toHaveBeenCalledWith('s3cret');
    expect(await access.findByText('Copied.')).toBeInTheDocument();
    write.mockRejectedValueOnce(new Error('plain HTTP'));
    await user.click(access.getByRole('button', { name: 'Copy code' }));
    expect(await access.findByText('Selected: copy it from here.')).toBeInTheDocument();
    expect(window.getSelection()?.toString()).toBe('s3cret');
  });

  it('makes a new code after asking, and goes on with it', async () => {
    daemon.token = 's3cret';
    daemon.on('POST /auth/token/rotate', () => {
      daemon.token = 'fresh';
      return { body: { token: 'fresh', saved: true } };
    });
    const store = open({ address: 'http://192.168.1.20:8080', token: 's3cret' });
    const access = await section(title);
    expect(await access.findByRole('button', { name: 'New code' })).toBeEnabled();
    await user.click(access.getByRole('button', { name: 'New code' }));
    expect(daemon.token).toBe('s3cret');
    expect(access.getByRole('alert')).toHaveTextContent('is signed out');
    await user.click(access.getByRole('button', { name: 'Make a new code' }));
    expect(await access.findByText('fresh')).toBeInTheDocument();
    expect(store.daemon.token).toBe('fresh');
    await waitFor(() => {
      expect(store.getState().connection.phase).toBe('live');
    });
    expect(window.localStorage.getItem('audio-ninja.daemons')).not.toContain('s3cret');
  });

  it('warns when a new code is not kept, and says when none was made', async () => {
    reachable();
    daemon.on('POST /auth/token/rotate', () => ({ status: 500, body: { error: 'disk full' } }));
    const store = open();
    const access = await section(title);
    expect(await access.findByRole('button', { name: 'New code' })).toBeEnabled();
    const renew = async () => {
      await user.click(access.getByRole('button', { name: 'New code' }));
      await user.click(access.getByRole('button', { name: 'Make a new code' }));
    };
    await renew();
    expect(await access.findByRole('alert')).toHaveTextContent(
      "Couldn't make a new code: disk full",
    );
    daemon.on('POST /auth/token/rotate', () => ({ body: { token: 'fresh', saved: false } }));
    await renew();
    expect(await access.findByText(/This code ends when the daemon stops/)).toBeInTheDocument();
    // This computer needs no code, and still doesn't.
    expect(store.daemon.token).toBeNull();
  });
});

describe('Outputs and inputs', () => {
  it('changes the default output and names the inputs', async () => {
    daemon.on('GET /input/devices', () => ({
      body: ['USB mic', 'Line in'].map((name) => ({
        id: name,
        name,
        device_type: '',
        max_channels: 2,
        available: true,
      })),
    }));
    room.change('POST /sinks/default', (body) => {
      daemon.change('sinks', { default_sink: (body as { sink_id: string }).sink_id });
      return { body };
    });
    open();
    const outputs = await section('Outputs and inputs');
    const select = await outputs.findByRole('combobox', { name: 'Default output' });
    expect(select).toHaveDisplayValue('This computer · HDMI');
    expect(await outputs.findByText('Inputs found: USB mic and Line in.')).toBeInTheDocument();
    await user.selectOptions(select, 'This computer · Built-in');
    await waitFor(() => {
      expect(select).toHaveDisplayValue('This computer · Built-in');
    });
    expect(room.sent).toEqual([['POST /sinks/default', { sink_id: stereo.id }]]);
  });

  it('says when the output is gone, unused, or there is none', async () => {
    daemon.topics.sinks = { default_sink: 'cpal:Old', active: [] };
    daemon.topics.speakers.routing_mode = 'manual';
    open();
    const outputs = await section('Outputs and inputs');
    expect(await outputs.findByRole('combobox')).toHaveDisplayValue('Old, not found');
    expect(outputs.getByText(/Not used now/)).toBeInTheDocument();
    expect(await outputs.findByText('No microphone or line input found.')).toBeInTheDocument();
    room.sinks = [];
    await user.click(outputs.getByRole('button', { name: 'Look again' }));
    expect(await outputs.findByText(/No output found/)).toBeInTheDocument();
  });
});

describe('Play from a phone', () => {
  const title = 'Play from a phone';

  it('turns a receiver on, and says who may then play', async () => {
    room.change('POST /receivers/dlna', (body) => {
      const next: Schemas['Receiver'] = { ...dlna, ...(body as object), state: 'waiting' };
      daemon.change('receivers', { receivers: [next] });
      return { body: next };
    });
    open();
    const receivers = await section(title);
    expect(receivers.getByText(/any device on this network can play/)).toBeInTheDocument();
    const control = receivers.getByRole('switch', { name: 'DLNA / UPnP' });
    expect(control).not.toBeChecked();
    expect(control).toHaveAccessibleDescription('Off');
    await user.click(control);
    await waitFor(() => {
      expect(control).toBeChecked();
    });
    expect(control).toHaveAccessibleDescription('Ready');
    expect(room.sent).toEqual([['POST /receivers/dlna', { enabled: true }]]);
  });

  it('says who plays, and what is wrong', async () => {
    daemon.topics.receivers = {
      policy: 'last_wins',
      active: { receiver: 'dlna', sender: { address: '192.168.1.9', name: 'Pixel' }, track: {} },
      receivers: [
        { ...dlna, enabled: true, state: 'active' },
        { ...dlna, id: 'x', label: 'Other', enabled: true, state: 'error', last_error: 'no port' },
      ],
    };
    open();
    const receivers = await section(title);
    expect(receivers.getByText('Playing now, from Pixel')).toBeInTheDocument();
    expect(receivers.getByText('Couldn’t start: no port')).toBeInTheDocument();
    // What this build doesn't have is in Sources, not here.
    expect(receivers.queryByText(/isn’t in this build/)).not.toBeInTheDocument();
  });

  it('changes the name and the port, only when saved', async () => {
    room.change('POST /receivers/dlna', (body) => {
      const next: Schemas['Receiver'] = { ...dlna, ...(body as object) };
      daemon.change('receivers', { receivers: [next] });
      return { body: next };
    });
    open();
    const receivers = await section(title);
    await user.click(receivers.getByText('Name and port'));
    const name = receivers.getByRole('textbox', { name: 'Name that apps show' });
    const port = receivers.getByRole('textbox', { name: 'Port' });
    const save = receivers.getByRole('button', { name: 'Save' });
    expect(save).toBeDisabled();
    await user.clear(port);
    await user.type(port, 'many');
    expect(save).toBeDisabled();
    await user.clear(port);
    await user.type(port, '49210');
    await user.clear(name);
    await user.type(name, 'Den{Enter}');
    await waitFor(() => {
      expect(room.sent).toEqual([['POST /receivers/dlna', { name: 'Den' }]]);
    });
  });

  it('sets who wins', async () => {
    room.change('POST /receivers', (body) => {
      daemon.change('receivers', body as Partial<Schemas['ReceiversView']>);
      return { body: daemon.topics.receivers };
    });
    open();
    const receivers = await section(title);
    expect(receivers.getByRole('radio', { name: 'The new one takes over' })).toBeChecked();
    await user.click(receivers.getByRole('radio', { name: 'What plays goes on' }));
    await waitFor(() => {
      expect(receivers.getByRole('radio', { name: 'What plays goes on' })).toBeChecked();
    });
  });

  it('puts the switch back and says why when it did not work', async () => {
    daemon.on('POST /receivers/dlna', () => ({ status: 409, body: { error: 'port in use' } }));
    open();
    const receivers = await section(title);
    await user.click(receivers.getByRole('switch'));
    expect(await receivers.findByRole('alert')).toHaveTextContent(
      "Couldn't turn DLNA / UPnP on: port in use",
    );
    expect(receivers.getByRole('switch')).not.toBeChecked();
  });
});

describe('Music library', () => {
  const title = 'Music library';

  it('adds and removes folders', async () => {
    room.change('POST /library/folders', (body) => {
      const { path } = body as { path: string };
      if (!path.startsWith('~')) return { status: 400, body: { error: 'not a full path' } };
      const folder = { id: 'more', name: 'More', path, available: false, error: 'Unplugged' };
      library = { ...library, folders: [...library.folders, folder] };
      return { status: 201, body: folder };
    });
    room.change('DELETE /library/folders/music', () => {
      library = { ...library, folders: library.folders.filter((f) => f.id !== 'music') };
      return { status: 204 };
    });
    open();
    const music = await section(title);
    expect(music.getByRole('list', { name: 'Music folders' })).toHaveTextContent(
      'Music/home/me/MusicRemove',
    );
    expect(music.getByText(/812 tracks/)).toBeInTheDocument();
    const path = music.getByRole('textbox', { name: 'Folder on the daemon’s computer' });
    await user.type(path, 'Songs{Enter}');
    expect(await music.findByRole('alert')).toHaveTextContent(
      "Couldn't add the folder: not a full path",
    );
    expect(path).toHaveValue('Songs');
    await user.clear(path);
    await user.type(path, '~/More{Enter}');
    expect(await music.findByText(/Unplugged/)).toBeInTheDocument();
    expect(path).toHaveValue('');
    await user.click(music.getByRole('button', { name: 'Remove Music' }));
    await waitFor(() => {
      expect(music.queryByText('/home/me/Music')).not.toBeInTheDocument();
    });
  });

  it('says what becomes of files that are sent, and changes it', async () => {
    room.change('POST /library/uploads', (body) => {
      library = { ...library, uploads: { ...library.uploads, ...(body as object) } };
      return { body: library };
    });
    open();
    const music = await section(title);
    const uploads = music.getByRole('switch', { name: 'Take files sent from other devices' });
    expect(uploads).toHaveAccessibleDescription('3 kept now, 1.2 GB');
    const keep = music.getByRole('combobox', { name: 'Delete sent files' });
    expect(keep).toHaveDisplayValue('After 30 days');
    expect(keep).toHaveAccessibleDescription(/the oldest go first/);
    await user.selectOptions(keep, 'Only when space runs out');
    await waitFor(() => {
      expect(keep).toHaveDisplayValue('Only when space runs out');
    });
    const largest = music.getByRole('textbox', { name: 'Largest file' });
    await user.clear(largest);
    await user.type(largest, '900{Enter}');
    await waitFor(() => {
      expect(largest).toHaveValue('900 MB');
    });
    await user.click(uploads);
    await waitFor(() => {
      expect(uploads).not.toBeChecked();
    });
    expect(music.queryByRole('combobox')).not.toBeInTheDocument();
    expect(room.sent.map(([, body]) => body)).toEqual([
      { keep_days: 0 },
      { max_file_mb: 900 },
      { enabled: false },
    ]);
  });

  it('starts empty, and says why it cannot be read', async () => {
    daemon.on('GET /library/folders', () => ({ status: 500, body: { error: 'broken' } }));
    open();
    const music = await section(title);
    expect(music.getByText('The music folders can’t be read: broken.')).toBeInTheDocument();
    library = { ...library, folders: [] };
    daemon.on('GET /library/folders', () => ({ body: library }));
    await user.click(music.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText(/No folders yet/)).toBeInTheDocument();
  });
});

describe('Saved setup and About', () => {
  it('say where the setup is, and which version runs', async () => {
    const store = open();
    expect((await section('Saved setup')).getByText('/setup.toml')).toBeInTheDocument();
    const about = await section('About');
    expect(
      await about.findByText('Audio Ninja 0.1.0 · daemon on this computer'),
    ).toBeInTheDocument();
    daemon.up = false;
    act(() => {
      daemon.drop();
    });
    await waitFor(() => {
      expect(store.getState().connection.phase).toBe('retrying');
    });
    expect(about.getByText(/its version isn’t known/)).toBeInTheDocument();
  });

  it('say when nothing is saved', async () => {
    daemon.topics.config = { ...daemon.topics.config, stored: null };
    open();
    expect(
      (await section('Saved setup')).getByText(/forgets everything when it stops/),
    ).toBeInTheDocument();
  });

  it('show nothing for what the daemon cannot do yet', async () => {
    open();
    await section('About');
    for (const name of [/Home Assistant/, /Export/, /Import/]) {
      expect(screen.queryByText(name)).not.toBeInTheDocument();
    }
  });
});

describe('Auracast broadcast (experimental)', () => {
  const title = 'Auracast broadcast (experimental)';
  let broadcast: Schemas['Auracast'];
  let sent: unknown[];

  beforeEach(() => {
    sent = [];
    broadcast = {
      available: true,
      unavailable: null,
      enabled: false,
      name: 'Audio Ninja',
      quality: 'high',
      code_set: false,
      state: 'off',
      problem: null,
      sink_id: 'bluetooth:auracast',
    };
    daemon.on('GET /auracast', () => ({ body: broadcast }));
    daemon.on('POST /auracast', (body) => {
      sent.push(body);
      const { code, ...rest } = body as Partial<Schemas['Auracast']> & { code?: string };
      broadcast = { ...broadcast, ...rest };
      if (code !== undefined) broadcast.code_set = code !== '';
      if (broadcast.enabled) broadcast.state = 'on_air';
      return { body: broadcast };
    });
  });

  it('isn’t there when this build can’t broadcast', async () => {
    broadcast.available = false;
    open();
    await waitFor(() => {
      expect(daemon.requests).toContain('GET /auracast');
    });
    await section('Play from a phone');
    expect(screen.queryByRole('region', { name: title })).not.toBeInTheDocument();
  });

  it('goes on the air, and says how to play on it', async () => {
    open();
    const s = await section(title);
    expect(s.getByText(/anyone near can listen/)).toBeInTheDocument();
    await user.click(s.getByRole('switch', { name: 'Broadcast' }));
    expect(sent).toEqual([{ enabled: true }]);
    expect(await s.findByText('On the air. Devices list it as “Audio Ninja”.')).toBeInTheDocument();
    expect(s.getByRole('link', { name: 'Room' })).toBeInTheDocument();
  });

  it('says what is in the way', async () => {
    broadcast = { ...broadcast, enabled: true, state: 'problem', problem: 'Bluetooth is off.' };
    open();
    const s = await section(title);
    expect(await s.findByText('Bluetooth is off.')).toBeInTheDocument();
    expect(s.getByRole('switch', { name: 'Broadcast' })).toBeChecked();
  });

  it('sets a code, keeps it, and removes it', async () => {
    open();
    const s = await section(title);
    await user.click(s.getByText('Name, code and quality'));
    const save = () => s.getByRole('button', { name: 'Save' });
    expect(save()).toBeDisabled();
    await user.click(s.getByRole('checkbox', { name: 'Listeners need a code' }));
    await user.type(s.getByRole('textbox', { name: 'Code' }), 'abc');
    expect(save()).toBeDisabled();
    await user.type(s.getByRole('textbox', { name: 'Code' }), '123');
    await user.click(save());
    expect(sent).toEqual([{ name: 'Audio Ninja', quality: 'high', code: 'abc123' }]);

    const name = await s.findByRole('textbox', { name: /^Name/ });
    await s.findByRole('textbox', { name: /^New code/ });
    await user.clear(name);
    await user.type(name, 'Patio');
    await user.click(save());
    expect(sent.at(-1)).toEqual({ name: 'Patio', quality: 'high' });

    await waitFor(() => {
      expect(s.getByRole('textbox', { name: /^Name/ })).toHaveValue('Patio');
    });
    await user.click(s.getByRole('checkbox', { name: 'Listeners need a code' }));
    await user.click(save());
    expect(sent.at(-1)).toEqual({ name: 'Patio', quality: 'high', code: '' });
  });
});
