import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { beforeEach, expect, it, vi } from 'vitest';

import { DaemonProvider } from '../api';
import { MockDaemon } from '../test/mockDaemon';
import { SeatedRoomPlan } from './SeatedRoomPlan';

let daemon: MockDaemon;
const user = userEvent.setup();

beforeEach(() => {
  daemon = new MockDaemon();
  // Two speakers 2 m away: 85 units of the drawing are a metre.
  const layout = daemon.layout;
  if (layout) layout.speakers = layout.speakers.map((s) => ({ ...s, distance: 2 }));
});

async function open() {
  const store = daemon.store();
  render(
    <DaemonProvider store={store}>
      <SeatedRoomPlan />
    </DaemonProvider>,
  );
  await screen.findByRole('group', { name: 'Speakers' });
}

const button = (name: string) => screen.getByRole('button', { name });
const bar = () => screen.getByRole('region', { name: 'Where you sit' });
const you = () => document.querySelector('.room-plan__you')?.getAttribute('transform');

/** Press the drawing `right` and `ahead` metres from the main seat. */
function tap(right: number, ahead: number) {
  const plan = screen.getByRole('group', { name: 'Speakers' });
  const [x = 0, y = 0, width = 0, height = 0] =
    plan.getAttribute('viewBox')?.split(' ').map(Number) ?? [];
  vi.spyOn(plan, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, width, height));
  fireEvent.click(plan, { clientX: right * 85 - x, clientY: -ahead * 85 - y });
}

it('centres the sound where you tap, and back at the main seat', async () => {
  await open();
  expect(within(bar()).queryByRole('list')).toBeNull();
  // A tap on the plan does nothing by itself.
  tap(1, 0);
  expect(daemon.requests).not.toContain('POST /seats/current');

  await user.click(button('Change seat'));
  expect(screen.getByRole('status')).toHaveTextContent('Tap where you sit');
  tap(-1.19, 0.32);
  expect(await screen.findByText('1.2 m left, 0.3 m ahead')).toBeVisible();
  expect(daemon.topics.seats.current).toEqual({ right_m: -1.2, front_m: 0.3, id: null });
  expect(you()).toBe('translate(-102 -25.5)');
  // The daemon's event can show the seat before its answer ends the choosing.
  await waitFor(() => {
    expect(button('Change seat')).toHaveFocus();
  });

  await user.click(button('Main seat'));
  await waitFor(() => {
    expect(daemon.topics.seats.current.id).toBe('main');
  });
  expect(you()).toBe('translate(0 0)');
});

it('works with the keyboard alone', async () => {
  await open();
  button('Change seat').focus();
  await user.keyboard('{Enter}');
  const dot = button('You: the main seat');
  expect(dot).toHaveFocus();
  await user.keyboard('{ArrowRight}{ArrowRight}{ArrowDown}');
  expect(dot).toHaveAccessibleName('You: 0.2 m right, 0.1 m back');
  expect(daemon.requests).not.toContain('POST /seats/current');
  await user.keyboard('{Enter}');
  await waitFor(() => {
    expect(daemon.topics.seats.current).toEqual({ right_m: 0.2, front_m: -0.1, id: null });
  });
});

it('leaves everything as it was on Cancel', async () => {
  await open();
  await user.click(button('Change seat'));
  await user.keyboard('{ArrowLeft}');
  await user.click(button('Cancel'));
  expect(you()).toBe('translate(0 0)');
  expect(screen.queryByRole('button', { name: /^You:/ })).toBeNull();
  expect(daemon.requests).not.toContain('POST /seats/current');
});

it('saves a seat with a name, goes back to it and removes it', async () => {
  daemon.topics.seats.current = { right_m: 0.8, front_m: 0, id: null };
  await open();
  await user.click(button('Save seat'));
  const name = screen.getByRole('textbox', { name: 'Name' });
  expect(name).toHaveFocus();
  expect(button('Save')).toBeDisabled();
  await user.type(name, ' Armchair {Enter}');
  const chair = await screen.findByRole('button', { name: 'Armchair' });
  expect(chair).toHaveAttribute('aria-pressed', 'true');
  expect(button('Main seat')).toHaveAttribute('aria-pressed', 'false');

  await user.click(button('Main seat'));
  await waitFor(() => {
    expect(button('Main seat')).toHaveAttribute('aria-pressed', 'true');
  });
  await user.click(chair);
  await waitFor(() => {
    expect(daemon.topics.seats.current).toEqual({ right_m: 0.8, front_m: 0, id: 'armchair' });
  });

  await user.click(await screen.findByRole('button', { name: 'Change seat' }));
  await user.click(button('Remove seat'));
  expect(screen.getByRole('alert')).toHaveTextContent('Remove “Armchair”?');
  await user.click(button('Remove'));
  expect(await screen.findByText('0.8 m right')).toBeVisible();
  expect(screen.queryByRole('button', { name: 'Armchair' })).toBeNull();
});

it('says when the distances were never set, and when the daemon refuses', async () => {
  daemon.topics.seats.distances_set = false;
  daemon.on('POST /seats/current', () => ({ status: 409, body: { error: 'set a layout first' } }));
  await open();
  expect(screen.queryByText(/1 m away/)).toBeNull();
  await user.click(button('Change seat'));
  expect(screen.getByText(/every speaker 1 m away/)).toBeVisible();
  expect(screen.getByRole('link', { name: 'Set the real distances' })).toBeVisible();
  tap(1, 0);
  expect(await screen.findByRole('alert')).toHaveTextContent(
    "Couldn't change the seat: set a layout first.",
  );
  expect(you()).toBe('translate(0 0)');
});

it('is only the plan without speakers, or with a daemon that has no seats', async () => {
  daemon.topics.seats.available = false;
  await open();
  expect(screen.queryByRole('region', { name: 'Where you sit' })).toBeNull();
});
