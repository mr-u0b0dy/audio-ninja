import { useMemo, useState } from 'react';
import type { KeyboardEvent } from 'react';

import { HEIGHT_RING, MARK, RING, layoutFormat, planOf, spotAt } from './geometry';
import type { Layer, Mark, Speaker, Spot } from './geometry';
import type { SpeakerLevel, SpeakerLevels } from './levels';
import { useReducedMotion } from './useReducedMotion';
import './room-plan.css';

/** At this charge and under, a speaker's battery shows on the plan. */
export const LOW_BATTERY = 20;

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
  /** Percent by speaker id, only for speakers that report one. */
  batteries?: Readonly<Record<string, number>> | undefined;
  /** Where the listener sits; the main seat when left out. */
  listener?: Spot | undefined;
  /** "I'm sitting here" (L9): called with the place that was pressed. */
  onPickSpot?: ((spot: Spot) => void) | undefined;
}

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
}: RoomPlanProps) {
  const still = useReducedMotion();
  const plan = useMemo(() => planOf(speakers), [speakers]);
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
        onKeyDown={move}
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
        <g
          className="room-plan__you"
          transform={`translate(${listener.x * unitsPerMetre} ${-listener.y * unitsPerMetre})`}
        >
          <circle r="7" />
          <text className="room-plan__label" y="22" textAnchor="middle">
            You
          </text>
        </g>
        {marks.map((mark) => (
          <SpeakerMark
            key={mark.id}
            mark={mark}
            name={names.get(mark.id) ?? mark.id}
            level={levels?.[mark.id]}
            battery={batteries[mark.id]}
            still={still}
            tabStop={mark.id === stop}
            onFocus={setCurrent}
          />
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
  onFocus,
}: {
  mark: Mark;
  name: string;
  level: SpeakerLevel | undefined;
  battery: number | undefined;
  still: boolean;
  tabStop: boolean;
  onFocus: (id: string) => void;
}) {
  const state = level ? (level.playing ? 'playing' : 'quiet') : 'rest';
  const low = battery !== undefined && battery <= LOW_BATTERY;
  const spoken = [
    name,
    ...(level ? [state] : []),
    ...(battery === undefined ? [] : [`battery ${Math.round(battery)} percent`]),
  ].join(', ');
  const glow = level?.playing ? (still ? STILL_GLOW : glowOf(level.db)) : 0;
  const { w, h } = MARK[layer];
  return (
    <g
      className={`speaker speaker--${layer} speaker--${state}`}
      transform={`translate(${x} ${y})`}
      role="img"
      aria-label={spoken}
      tabIndex={tabStop ? 0 : -1}
      data-speaker={id}
      onFocus={() => {
        onFocus(id);
      }}
    >
      <title>{name}</title>
      {glow > 0 ? (
        <>
          <Shape layer={layer} className="speaker__glow speaker__glow--far" grow={glow} />
          <Shape layer={layer} className="speaker__glow" grow={glow / 2} />
        </>
      ) : null}
      <Shape layer={layer} className="speaker__mark" />
      <Shape layer={layer} className="speaker__focus" grow={5} />
      <text
        className="room-plan__label speaker__label"
        x={label.dx}
        y={label.dy}
        textAnchor={label.anchor}
      >
        {label.text}
      </text>
      {low ? (
        <g transform={`translate(${w + 6} ${-h - 4})`}>
          <g className="speaker__battery">
            <rect x="-16" y="-9" width="32" height="18" rx="4" />
            <text y="4" textAnchor="middle">
              {Math.round(battery)}%
            </text>
          </g>
        </g>
      ) : null}
    </g>
  );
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
