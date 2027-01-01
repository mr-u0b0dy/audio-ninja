import { fireEvent, render, screen, within } from '@testing-library/react';
import { userEvent } from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';

import { readPresets } from '../test/presets';
import { setReducedMotion } from '../test/viewport';
import { RING } from './geometry';
import { RoomPlan } from './RoomPlan';

const PRESETS = readPresets();
const layout = PRESETS.find((p) => p.name === '7.1.4') ?? { name: '', speakers: [] };
const names = () => screen.getAllByRole('img').map((s) => s.getAttribute('aria-label'));
const mark = (name: string | RegExp) => screen.getByRole('img', { name });
const glow = (name: string | RegExp) =>
  mark(name).querySelector('.speaker__glow--far')?.getAttribute('r');

/** The drawing in short: its box, its rings, and each speaker's name, shape, place and label. */
function drawing(): string {
  const svg = screen.getByRole('group', { name: 'Speakers' });
  const rings = [...svg.querySelectorAll('.room-plan__ring')].map((r) => r.getAttribute('r'));
  const speakers = screen.getAllByRole('img').map((s) => {
    const label = s.querySelector('text');
    const at = ['x', 'y', 'text-anchor'].map((a) => label?.getAttribute(a)).join(' ');
    const shape = s.querySelector('.speaker__mark')?.tagName;
    const [name, place] = [s.getAttribute('aria-label'), s.getAttribute('transform')];
    return `${name}: ${shape} ${place}, "${label?.textContent}" at ${at}`;
  });
  return [svg.getAttribute('viewBox'), `rings ${rings.join(' ')}`, ...speakers].join('\n');
}

it.each(PRESETS)('draws $name', (preset) => {
  render(<RoomPlan layout={preset} />);
  expect(names()).toHaveLength(preset.speakers.length);
  expect(drawing()).toMatchSnapshot();
});

describe('speakers', () => {
  it('are at rest while nothing plays', () => {
    render(<RoomPlan layout={layout} />);
    expect(mark('Side left')).toHaveClass('speaker--rest');
    expect(screen.queryByText('Outline = quiet now')).not.toBeInTheDocument();
  });

  it('glow with their level, and say in words that they play', () => {
    const levels = {
      FL: { db: 0, playing: true },
      FR: { db: -30, playing: true },
      C: { db: -90, playing: false },
    };
    render(<RoomPlan layout={layout} levels={levels} />);
    expect(glow('Front left, playing')).toBe('35');
    expect(glow('Front right, playing')).toBe('25');
    expect(glow('Centre, quiet')).toBeUndefined();
    expect(mark('Centre, quiet')).toHaveClass('speaker--quiet');
    expect(screen.getByText('Outline = quiet now')).toBeInTheDocument();
  });

  it('keep one glow at any level when motion is reduced', () => {
    const at = (db: number) => <RoomPlan layout={layout} levels={{ FL: { db, playing: true } }} />;
    const { rerender } = render(at(0));
    expect(glow('Front left, playing')).toBe('35');
    setReducedMotion(true);
    const still = glow('Front left, playing');
    expect(still).toBe('25');
    for (const db of [-3, -20, -55]) {
      rerender(at(db));
      expect(glow('Front left, playing')).toBe(still);
    }
  });

  it('show a battery only when it is low, and say it whenever it is known', () => {
    const batteries = {
      RL: { percent: 72, charging: null },
      RR: { percent: 20, charging: false },
      C: { percent: 12, charging: true },
    };
    render(<RoomPlan layout={layout} batteries={batteries} />);
    for (const name of [
      'Front left',
      'Rear left, battery 72 percent',
      'Rear right, battery 20 percent',
      'Centre, battery 12 percent, charging',
    ]) {
      // Who presses a speaker by voice says its label, and the charge is no part of that.
      expect(mark(name)).not.toHaveTextContent('%');
    }
    expect(screen.getAllByText(/%/).map((text) => text.textContent)).toEqual(['20%']);
  });

  it('are one stop for the keyboard, with arrow keys between them', async () => {
    const user = userEvent.setup();
    render(<RoomPlan layout={layout} />);
    const order = names();
    await user.tab();
    expect(mark(order[0] ?? '')).toHaveFocus();
    await user.keyboard('{ArrowRight}{ArrowDown}');
    expect(mark(order[2] ?? '')).toHaveFocus();
    await user.keyboard('{ArrowLeft}');
    expect(mark(order[1] ?? '')).toHaveFocus();
    await user.keyboard('{End}{ArrowRight}');
    expect(mark(order.at(-1) ?? '')).toHaveFocus();
    await user.tab();
    expect(document.body).toHaveFocus();
    await user.tab({ shift: true });
    expect(mark(order.at(-1) ?? '')).toHaveFocus();
    await user.keyboard('{Home}');
    expect(mark(order[0] ?? '')).toHaveFocus();
  });
});

it('names the room, its format and its zones', () => {
  const { rerender } = render(
    <RoomPlan
      layout={{ ...layout, name: 'Living room' }}
      zones={[{ id: 'k', name: 'Kitchen', detail: 'Stereo zone · DLNA' }]}
    />,
  );
  expect(screen.getByRole('region', { name: 'Room' })).toHaveTextContent('Living room · 7.1.4');
  const zones = within(screen.getByRole('list', { name: 'Stereo zones' }));
  expect(zones.getByRole('listitem')).toHaveTextContent('Kitchen Stereo zone · DLNA');
  rerender(<RoomPlan layout={layout} />);
  expect(screen.getByText('7.1.4')).toBeInTheDocument();
  expect(screen.queryByRole('list', { name: 'Stereo zones' })).not.toBeInTheDocument();
});

it('moves the listener, and tells where the plan was pressed', () => {
  const onPickSpot = vi.fn();
  render(<RoomPlan layout={layout} listener={{ x: 0.5, y: -0.5 }} onPickSpot={onPickSpot} />);
  expect(screen.getByText('You').parentElement).toHaveAttribute(
    'transform',
    `translate(${RING / 2} ${RING / 2})`,
  );
  const drawing = screen.getByRole('group', { name: 'Speakers' });
  const [x = 0, y = 0, width = 0, height = 0] = (drawing.getAttribute('viewBox') ?? '')
    .split(' ')
    .map(Number);
  drawing.getBoundingClientRect = () => new DOMRect(0, 0, width, height);
  fireEvent.click(drawing, { clientX: RING - x, clientY: -y });
  expect(onPickSpot).toHaveBeenCalledOnce();
  expect(onPickSpot).toHaveBeenCalledWith({ x: 1, y: expect.closeTo(0) as number });
});
