import { useEffect, useMemo, useRef, useState } from 'react';
import type { KeyboardEvent, PointerEvent } from 'react';

import { describeBattery, isLow } from '../battery/battery';
import type { Battery } from '../battery/battery';
import {
  HEIGHT_RING,
  MARK,
  RING,
  canDrag,
  layoutFormat,
  placementAt,
  planOf,
  spotAt,
} from './geometry';
import type { Layer, Mark, Placement, Plan, Speaker, Spot } from './geometry';
import type { SpeakerLevel, SpeakerLevels } from './levels';
import { describePlace } from './seats';
import { useReducedMotion } from './useReducedMotion';
import './room-plan.css';

export interface Zone {
  id: string;
  name: string;
  /** What it is, such as "Stereo zone · DLNA". */
  detail: string;
}

export interface RoomPlanProps {
  layout: { name: string; speakers: readonly Speaker[] };
  /** Leave out while nothing plays: the speakers are then at rest, not quiet. */
  levels?: SpeakerLevels | undefined;
  zones?: readonly Zone[] | undefined;
  /** By speaker id, only for speakers that report one. The plan draws those that are low. */
  batteries?: Readonly<Record<string, Battery>> | undefined;
  /** Where the listener sits; the main seat when left out. */
  listener?: Spot | undefined;
  /** Choosing a seat: called with the place that was pressed, or where the dot was on Enter. */
  onPickSpot?: ((spot: Spot) => void) | undefined;
  /** With `onPickSpot`: the arrow keys want the listener's dot here. */
  onAim?: ((spot: Spot) => void) | undefined;
  /** The speaker that stands out, with `tag` beside it. */
  selected?: string | null | undefined;
  /** A few words about the selected speaker, such as "SL · 110° · 2.6 m". */
  tag?: string | undefined;
  /** Makes each speaker a button. */
  onSelect?: ((id: string) => void) | undefined;
  /** Makes speakers draggable: called on every step with where it is now. */
  onMove?: ((id: string, to: Placement) => void) | undefined;
}

/** A press on a speaker; a drag once it has gone a few pixels. */
interface Drag {
  /** As it stood when pressed. */
  speaker: Speaker;
  /** The scale it started with. */
  plan: Plan;
  /** Where the drawing was: it may move on the page when a drag changes what is around it. */
  on: DOMRect;
  /** Where in the room it was pressed, and its mark's middle. */
  pressed: Spot;
  middle: Spot;
  from: { x: number; y: number };
  moving: boolean;
}
const DRAG_FROM_PX = 4;
/** How far around a mark's middle a press still means that speaker, in drawing units. */
const REACH = 34;

/**
 * The room from above: speakers where the layout has them, lit by their level. It draws only
 * what it is given; `LiveRoomPlan` follows the daemon.
 *
 * The keyboard stops at the plan once and the arrow keys move between speakers.
 */
export function RoomPlan({
  layout: { name, speakers },
  levels,
  zones = [],
  batteries = {},
  listener = { x: 0, y: 0 },
  onPickSpot,
  onAim,
  selected = null,
  tag,
  onSelect,
  onMove,
}: RoomPlanProps) {
  const still = useReducedMotion();
  const [drag, setDrag] = useState<Drag | null>(null);
  const held = drag?.plan;
  const plan = useMemo(() => planOf(speakers, held), [speakers, held]);
  const [current, setCurrent] = useState<string | null>(null);
  const { marks, viewBox, unitsPerMetre } = plan;
  const names = new Map(speakers.map((s) => [s.id, s.name]));
  const layers = new Set(marks.map((m) => m.layer));
  const format = layoutFormat(speakers);
  const stop = marks.some((m) => m.id === current) ? current : marks[0]?.id;

  function move(event: KeyboardEvent<SVGSVGElement>) {
    const at = marks.findIndex((m) => m.id === stop);
    const to = {
      ArrowRight: at + 1,
      ArrowDown: at + 1,
      ArrowLeft: at - 1,
      ArrowUp: at - 1,
      Home: 0,
      End: marks.length - 1,
    }[event.key];
    if (to === undefined || event.altKey || event.ctrlKey || event.metaKey) return;
    event.preventDefault();
    const next = marks[Math.min(marks.length - 1, Math.max(0, to))];
    if (!next) return;
    setCurrent(next.id);
    event.currentTarget.querySelector<SVGGElement>(`[data-speaker="${next.id}"]`)?.focus();
  }

  /** Pointers and not HTML drag and drop, which touch screens don't have. */
  function press(event: PointerEvent<SVGSVGElement>) {
    if (!onMove || !event.isPrimary || event.button !== 0) return;
    const id = speakerAt(event.target);
    const speaker = speakers.find((s) => s.id === id);
    const mark = marks.find((m) => m.id === id);
    if (!speaker || !mark || !canDrag(speaker)) return;
    const from = { x: event.clientX, y: event.clientY };
    const on = event.currentTarget.getBoundingClientRect();
    setDrag({
      speaker,
      plan,
      on,
      pressed: spotAt(from, on, plan),
      middle: { x: mark.x / unitsPerMetre, y: -mark.y / unitsPerMetre },
      from,
      moving: false,
    });
  }

  function dragTo(event: PointerEvent<SVGSVGElement>) {
    if (!drag || !onMove) return;
    const at = { x: event.clientX, y: event.clientY };
    if (!drag.moving) {
      if (Math.hypot(at.x - drag.from.x, at.y - drag.from.y) < DRAG_FROM_PX) return;
      // Only now: a captured pointer's click goes to the plan, not to the speaker.
      event.currentTarget.setPointerCapture(event.pointerId);
      setDrag({ ...drag, moving: true });
      onSelect?.(drag.speaker.id);
    }
    const spot = spotAt(at, drag.on, drag.plan);
    const { pressed, middle } = drag;
    const to = { x: middle.x + spot.x - pressed.x, y: middle.y + spot.y - pressed.y };
    onMove(drag.speaker.id, placementAt(drag.speaker, to, drag.plan));
  }

  const letGo = () => {
    setDrag(null);
  };

  return (
    <section className="room-plan" aria-label="Room">
      <header className="room-plan__header">
        <p className="room-plan__caption">{name === format ? format : `${name} · ${format}`}</p>
        {zones.length > 0 ? (
          <ul className="room-plan__zones" aria-label="Stereo zones">
            {zones.map((zone) => (
              <li key={zone.id} className="room-plan__zone">
                <span className="room-plan__zone-name">{zone.name}</span> {zone.detail}
              </li>
            ))}
          </ul>
        ) : null}
      </header>
      <svg
        className="room-plan__drawing"
        viewBox={`${viewBox.x} ${viewBox.y} ${viewBox.width} ${viewBox.height}`}
        role="group"
        aria-label="Speakers"
        data-picking={onPickSpot ? '' : undefined}
        data-dragging={drag?.moving ? '' : undefined}
        onKeyDown={move}
        onPointerDown={press}
        onPointerMove={dragTo}
        onPointerUp={letGo}
        onPointerCancel={letGo}
        onClick={
          onPickSpot
            ? (event) => {
                const press = { x: event.clientX, y: event.clientY };
                onPickSpot(spotAt(press, event.currentTarget.getBoundingClientRect(), plan));
              }
            : undefined
        }
      >
        <circle className="room-plan__ring" r={RING} />
        {layers.has('height') ? (
          <circle className="room-plan__ring room-plan__ring--height" r={HEIGHT_RING} />
        ) : null}
        <You
          at={{ x: listener.x * unitsPerMetre, y: -listener.y * unitsPerMetre }}
          listener={listener}
          onAim={onPickSpot && onAim}
          onPick={onPickSpot}
        />
        {/* A finger is wider than a mark. Under all marks, so that none is in another's way. */}
        {onSelect
          ? marks.map((mark) => (
              <circle
                key={mark.id}
                className="room-plan__reach"
                cx={mark.x}
                cy={mark.y}
                r={REACH}
                data-reach={mark.id}
                data-draggable={onMove ? '' : undefined}
                onClick={() => {
                  onSelect(mark.id);
                }}
              />
            ))
          : null}
        {marks.map((mark) => (
          <SpeakerMark
            key={mark.id}
            mark={mark}
            name={names.get(mark.id) ?? mark.id}
            level={levels?.[mark.id]}
            battery={batteries[mark.id]}
            still={still}
            tabStop={mark.id === stop}
            selected={mark.id === selected}
            draggable={onMove !== undefined}
            onFocus={setCurrent}
            onSelect={onSelect}
          />
        ))}
        {marks
          .filter((mark) => tag && mark.id === selected)
          .map((mark) => (
            <Tag key={mark.id} mark={mark} text={tag ?? ''} plan={plan} />
          ))}
      </svg>
      <ul className="room-plan__legend" aria-hidden="true">
        {LEGEND.filter(([layer]) => layers.has(layer)).map(([layer, text]) => (
          <li key={layer}>
            <svg
              className={`speaker speaker--${layer} speaker--${levels ? 'playing' : 'rest'}`}
              width="12"
              height="12"
              viewBox="-17 -17 34 34"
            >
              <Shape layer={layer} className="speaker__mark" />
            </svg>
            {text}
          </li>
        ))}
        {levels ? <li>Outline = quiet now</li> : null}
      </ul>
    </section>
  );
}

/** How far an arrow key moves the dot, in metres; less with Shift. */
const KEY_STEP = 0.1;
const SMALL_KEY_STEP = 0.05;

function You({
  at,
  listener,
  onAim,
  onPick,
}: {
  at: { x: number; y: number };
  listener: Spot;
  onAim: ((spot: Spot) => void) | undefined;
  onPick: ((spot: Spot) => void) | undefined;
}) {
  const aiming = onAim !== undefined;
  const dot = useRef<SVGGElement>(null);
  useEffect(() => {
    if (aiming) dot.current?.focus({ preventScroll: true });
  }, [aiming]);

  function press(event: KeyboardEvent<SVGGElement>) {
    if (!onAim || event.altKey || event.ctrlKey || event.metaKey) return;
    const step = event.shiftKey ? SMALL_KEY_STEP : KEY_STEP;
    const move = {
      ArrowLeft: { x: -step, y: 0 },
      ArrowRight: { x: step, y: 0 },
      ArrowUp: { x: 0, y: step },
      ArrowDown: { x: 0, y: -step },
    }[event.key];
    if (!move && event.key !== 'Enter' && event.key !== ' ') return;
    event.preventDefault();
    // The plan's own arrow keys go from speaker to speaker.
    event.stopPropagation();
    if (move) onAim({ x: listener.x + move.x, y: listener.y + move.y });
    else onPick?.(listener);
  }

  return (
    <g
      ref={dot}
      className="room-plan__you"
      transform={`translate(${at.x} ${at.y})`}
      {...(aiming
        ? {
            role: 'button',
            tabIndex: 0,
            'aria-label': `You: ${describePlace(listener)}`,
            'aria-description': 'The arrow keys move it, Enter chooses it',
            onKeyDown: press,
          }
        : {})}
    >
      {aiming ? <circle className="room-plan__aim" r="14" /> : null}
      <circle className="room-plan__dot" r="7" />
      <text className="room-plan__label" y={aiming ? 30 : 22} textAnchor="middle">
        You
      </text>
    </g>
  );
}

const LEGEND: [Layer, string][] = [
  ['ear', 'Ear level'],
  ['height', 'Height'],
  ['low', 'Low'],
  ['sub', 'Sub'],
];

function SpeakerMark({
  mark: { id, layer, x, y, label },
  name,
  level,
  battery,
  still,
  tabStop,
  selected,
  draggable,
  onFocus,
  onSelect,
}: {
  mark: Mark;
  name: string;
  level: SpeakerLevel | undefined;
  battery: Battery | undefined;
  still: boolean;
  tabStop: boolean;
  selected: boolean;
  draggable: boolean;
  onFocus: (id: string) => void;
  onSelect: ((id: string) => void) | undefined;
}) {
  const state = level ? (level.playing ? 'playing' : 'quiet') : 'rest';
  const spoken = [
    name,
    // As it is written beside the mark: who presses it by voice says what they see.
    ...(onSelect && label.text !== name ? [label.text] : []),
    ...(level ? [state] : []),
    ...(battery === undefined ? [] : [describeBattery(battery).toLowerCase()]),
  ].join(', ');
  const glow = level?.playing ? (still ? STILL_GLOW : glowOf(level.db)) : 0;
  const { w, h } = MARK[layer];
  return (
    <>
      <g
        className={`speaker speaker--${layer} speaker--${state}`}
        transform={`translate(${x} ${y})`}
        role={onSelect ? 'button' : 'img'}
        aria-label={spoken}
        aria-pressed={onSelect ? selected : undefined}
        tabIndex={tabStop ? 0 : -1}
        data-speaker={id}
        data-draggable={draggable ? '' : undefined}
        onFocus={() => {
          onFocus(id);
        }}
        onClick={
          onSelect
            ? () => {
                onSelect(id);
              }
            : undefined
        }
        onKeyDown={
          onSelect
            ? (event) => {
                if (event.key !== 'Enter' && event.key !== ' ') return;
                event.preventDefault();
                onSelect(id);
              }
            : undefined
        }
      >
        {/* The space keeps the title apart from the label below for tools that read both as one text. */}
        <title>{name}</title>{' '}
        {glow > 0 ? (
          <>
            <Shape layer={layer} className="speaker__glow speaker__glow--far" grow={glow} />
            <Shape layer={layer} className="speaker__glow" grow={glow / 2} />
          </>
        ) : null}
        <Shape layer={layer} className="speaker__mark" />
        {selected ? <Shape layer={layer} className="speaker__selected" grow={5} /> : null}
        <Shape layer={layer} className="speaker__focus" grow={selected ? 9 : 5} />
        <text
          className="room-plan__label speaker__label"
          x={label.dx}
          y={label.dy}
          textAnchor={label.anchor}
        >
          {label.text}
        </text>
      </g>
      {battery && isLow(battery) ? (
        // Beside the button, not in it: the button's label is the speaker's.
        <g aria-hidden="true" transform={`translate(${x + w + 6} ${y - h - 4})`}>
          <g className="speaker__battery">
            <rect x="-16" y="-9" width="32" height="18" rx="4" />
            <text y="4" textAnchor="middle">
              {battery.percent}%
            </text>
          </g>
        </g>
      ) : null}
    </>
  );
}

const TAG = { height: 24, padding: 8, character: 6.6, gap: 14 };

/** On top of everything: above, below or beside its speaker, wherever it hides no other. */
function Tag({ mark, text, plan }: { mark: Mark; text: string; plan: Plan }) {
  const { marks, viewBox } = plan;
  const { w, h } = MARK[mark.layer];
  const { height, gap } = TAG;
  const width = text.length * TAG.character + 2 * TAG.padding;
  const inside = (x: number) =>
    Math.max(viewBox.x + 4, Math.min(viewBox.x + viewBox.width - width - 4, x));
  const beside = mark.x > 0 ? mark.x + w + gap : mark.x - w - gap - width;
  const places = [
    { x: inside(mark.x - width / 2), y: mark.y - h - gap - height },
    { x: inside(mark.x - width / 2), y: mark.y + h + gap + 8 },
    { x: beside, y: mark.y - height / 2 },
  ].filter(
    (at) =>
      at.x === inside(at.x) && at.y >= viewBox.y && at.y + height <= viewBox.y + viewBox.height,
  );
  const hides = (at: { x: number; y: number }) =>
    marks.some((m) => {
      const size = MARK[m.layer];
      return (
        m.x + size.w > at.x &&
        m.x - size.w < at.x + width &&
        m.y + size.h > at.y &&
        m.y - size.h < at.y + height
      );
    });
  const { x, y } = places.find((at) => !hides(at)) ??
    places[0] ?? { x: inside(mark.x - width / 2), y: viewBox.y };
  return (
    <g className="room-plan__tag" transform={`translate(${x} ${y})`} aria-hidden="true">
      <rect width={width} height={TAG.height} rx="4" />
      <text x={width / 2} y="16" textAnchor="middle">
        {text}
      </text>
    </g>
  );
}

function speakerAt(target: EventTarget): string | null {
  if (!(target instanceof Element)) return null;
  const mark = target.closest<SVGElement>('[data-speaker], [data-reach]');
  return mark?.dataset.speaker ?? mark?.dataset.reach ?? null;
}

function Shape({ layer, className, grow = 0 }: { layer: Layer; className: string; grow?: number }) {
  const { w, h } = MARK[layer];
  if (layer === 'height') {
    const r = w + grow;
    return <path className={className} d={`M0 ${-r}L${r} 0L0 ${r}L${-r} 0Z`} />;
  }
  if (layer === 'sub') {
    return (
      <rect
        className={className}
        x={-w - grow}
        y={-h - grow}
        width={2 * (w + grow)}
        height={2 * (h + grow)}
        rx={4 + grow}
      />
    );
  }
  return <circle className={className} r={w + grow} />;
}

/** How far the glow of a speaker at full level reaches. */
const FULL_GLOW = 20;
const STILL_GLOW = 10;
const GLOW_FROM_DB = -60;

/** Loudness, near enough: the reach grows evenly with the decibels. */
function glowOf(db: number): number {
  const part = Math.min(1, Math.max(0, 1 - db / GLOW_FROM_DB));
  return Math.round(part * FULL_GLOW * 2) / 2;
}
