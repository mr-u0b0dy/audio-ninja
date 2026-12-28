import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';

import { DaemonProvider } from '../../api';
import type { Schemas } from '../../api';
import { MockDaemon } from '../../test/mockDaemon';
import { ReceiversSection } from './ReceiversSection';
import { SendspinSection } from './SendspinSection';

const user = userEvent.setup();
let daemon: MockDaemon;
let sent: [string, unknown][];

beforeEach(() => {
  daemon = new MockDaemon();
  sent = [];
});

describe('Pairing servers that play here', () => {
  const sendspin: Schemas['Receiver'] = {
    id: 'sendspin',
    label: 'Sendspin',
    enabled: true,
    state: 'waiting',
    name: 'Living room',
    port: 8928,
    pairing: { unpaired_access: true, open: false, wrong_codes: 0, servers: [] },
  };
  const show = (pairing: Partial<Schemas['ReceiverPairing']>, part = {}) => {
    const before = daemon.topics.receivers.receivers[0]?.pairing ?? sendspin.pairing;
    const next = { ...sendspin, ...part, pairing: { ...before, ...pairing } };
    daemon.change('receivers', { receivers: [next as Schemas['Receiver']] });
    return next;
  };

  beforeEach(() => {
    daemon.topics.receivers = { policy: 'last_wins', active: null, receivers: [sendspin] };
    daemon.on('POST /receivers/sendspin/pairing', (body) => {
      sent.push(['POST', body]);
      return { body: show(body as object) };
    });
  });

  async function open() {
    render(
      <DaemonProvider store={daemon.store()}>
        <ReceiversSection />
      </DaemonProvider>,
    );
    return within(await screen.findByRole('group', { name: 'Pairing with Sendspin' }));
  }

  it('shows the code to type into the server, and who is paired then', async () => {
    const pairing = await open();
    await user.click(pairing.getByRole('button', { name: 'Pair a server' }));
    expect(sent).toEqual([['POST', { open: true }]]);
    const status = pairing.getByRole('status');
    await waitFor(() => {
      expect(status).toHaveTextContent('Now add or pair Audio Ninja in the server');
    });
    show({ code: '012345' });
    await waitFor(() => {
      expect(status).toHaveTextContent('Type this code into the server:012-345');
    });
    show({ code: '678901', wrong_codes: 1 });
    await waitFor(() => {
      expect(status).toHaveTextContent('That code was wrong. Type this one');
    });
    show({
      open: false,
      just_paired: 'Music Assistant',
      servers: [{ id: 'ma', name: 'Music Assistant', connected: true }],
    });
    await waitFor(() => {
      expect(status).toHaveTextContent('Paired with “Music Assistant”.');
    });
    expect(pairing.getByRole('list', { name: 'Paired servers' })).toHaveTextContent(
      'Music AssistantPaired, connectedForget',
    );
  });

  it('stops pairing, and says who wants to pair', async () => {
    const pairing = await open();
    show({ open: true });
    await user.click(await pairing.findByRole('button', { name: 'Stop pairing' }));
    expect(sent).toEqual([['POST', { open: false }]]);
    show({ waiting: 'Music Assistant' });
    expect(await pairing.findByText(/“Music Assistant” wants to pair/)).toBeInTheDocument();
  });

  it('keeps out who is not paired, and forgets a server', async () => {
    show({ servers: [{ id: 'ma', name: 'Music Assistant', connected: false }] });
    daemon.on('DELETE /receivers/sendspin/pairing/ma', () => ({ body: show({ servers: [] }) }));
    const pairing = await open();
    const only = pairing.getByRole('switch', { name: 'Only paired servers can play' });
    expect(only).not.toBeChecked();
    await user.click(only);
    await waitFor(() => {
      expect(only).toBeChecked();
    });
    expect(sent).toEqual([['POST', { unpaired_access: false }]]);
    await user.click(pairing.getByRole('button', { name: 'Forget Music Assistant' }));
    await waitFor(() => {
      expect(pairing.queryByRole('list')).not.toBeInTheDocument();
    });
  });

  it('shows the token only when asked for', async () => {
    daemon.on('GET /receivers/sendspin/pairing/token', () => ({ body: { token: 'SP:0abc' } }));
    const pairing = await open();
    await user.click(pairing.getByText('Pair with a token instead'));
    expect(daemon.requests).not.toContain('GET /receivers/sendspin/pairing/token');
    await user.click(pairing.getByRole('button', { name: 'Show token' }));
    expect(await pairing.findByText('SP:0abc')).toBeInTheDocument();
    await user.click(pairing.getByText('Pair with a token instead'));
    await waitFor(() => {
      expect(pairing.queryByText('SP:0abc')).not.toBeInTheDocument();
    });
  });

  it('has nothing to pair while it is off', async () => {
    show({}, { enabled: false, state: 'off' });
    render(
      <DaemonProvider store={daemon.store()}>
        <ReceiversSection />
      </DaemonProvider>,
    );
    await screen.findByRole('switch', { name: 'Sendspin' });
    expect(screen.queryByRole('group', { name: /Pairing/ })).not.toBeInTheDocument();
  });
});

describe('Pairing players that Audio Ninja plays on', () => {
  const kitchen: Schemas['SendspinPlayer'] = {
    id: 'k1',
    name: 'Kitchen',
    connected: true,
    paired: false,
    forgot: false,
    unpaired_access: false,
    takes_code: true,
    takes_token: true,
  };
  let players: Schemas['SendspinPlayer'][];
  let enabled: boolean;

  beforeEach(() => {
    vi.useFakeTimers({ shouldAdvanceTime: true, advanceTimeDelta: 100 });
    players = [kitchen];
    enabled = true;
    daemon.on('GET /sendspin/players', () => ({ body: { enabled, players } }));
    daemon.on('POST /sendspin/players/k1/pairing', (body) => {
      sent.push(['POST', body]);
      return { body: players[0] };
    });
    daemon.on('DELETE /sendspin/players/k1/pairing', () => {
      players = [kitchen];
      return { status: 204 };
    });
    daemon.on('DELETE /sendspin/players/k1', () => {
      players = [kitchen];
      return { status: 204 };
    });
    return () => vi.useRealTimers();
  });

  function open() {
    render(
      <DaemonProvider store={daemon.store()}>
        <SendspinSection />
      </DaemonProvider>,
    );
  }
  const typing = userEvent.setup({ delay: null });
  const list = async () => within(await screen.findByRole('list'));

  it('asks for a code, says when it was wrong, and unpairs', async () => {
    open();
    const row = await list();
    expect(row.getByText('Plays only once paired')).toBeInTheDocument();
    players = [
      { ...kitchen, pairing: { state: 'enter_code', digits: 6, dynamic: true, wrong_codes: 0 } },
    ];
    await typing.click(row.getByRole('button', { name: 'Pair Kitchen' }));
    const field = await row.findByRole('textbox', { name: 'Code, 6 digits' });
    expect(row.getByRole('status')).toHaveTextContent('shows or says now');
    await typing.type(field, '123-456{Enter}');
    await waitFor(() => {
      expect(sent).toEqual([
        ['POST', {}],
        ['POST', { code: '123-456' }],
      ]);
    });
    players = [
      { ...kitchen, pairing: { state: 'enter_code', digits: 6, dynamic: true, wrong_codes: 1 } },
    ];
    expect(await row.findByText(/That code was wrong/, {}, { timeout: 5000 })).toBeInTheDocument();
    expect(row.getByRole('textbox')).toHaveValue('');
    players = [{ ...kitchen, paired: true }];
    expect(await row.findByText('Paired', {}, { timeout: 5000 })).toBeInTheDocument();
    await typing.click(row.getByRole('button', { name: 'Unpair Kitchen' }));
    expect(await row.findByText('Plays only once paired')).toBeInTheDocument();
  });

  it('pairs with a token, and says why it did not work', async () => {
    open();
    const row = await list();
    await typing.click(row.getByRole('button', { name: 'Pair Kitchen with a token' }));
    await typing.type(row.getByRole('textbox', { name: 'The player’s token' }), ' SP:0abc ');
    players = [{ ...kitchen, pairing: { state: 'failed', reason: 'the token was not right' } }];
    await typing.click(row.getByRole('button', { name: 'Send' }));
    expect(sent).toEqual([['POST', { token: 'SP:0abc' }]]);
    expect(await row.findByText('Not paired: the token was not right')).toBeInTheDocument();
    expect(row.getByRole('button', { name: 'Pair Kitchen' })).toBeEnabled();
  });

  it('passes on what the player says, and stops', async () => {
    players = [{ ...kitchen, pairing: { state: 'waiting', message: 'Press the button' } }];
    open();
    const row = await list();
    expect(row.getByText('It says: Press the button')).toBeInTheDocument();
    await typing.click(row.getByRole('button', { name: 'Stop pairing Kitchen' }));
    expect(await row.findByRole('button', { name: 'Pair Kitchen' })).toBeInTheDocument();
  });

  it('is not there without a Sendspin server', async () => {
    enabled = false;
    open();
    await waitFor(() => {
      expect(daemon.requests).toContain('GET /sendspin/players');
    });
    expect(screen.queryByRole('region')).not.toBeInTheDocument();
  });
});
