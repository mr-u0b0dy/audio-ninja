import { Fragment, useState } from 'react';

import type { Schemas } from '../../api';
import { BatteryLevel } from '../../battery/BatteryLevel';
import { describeBattery, writeBattery } from '../../battery/battery';
import type { Battery } from '../../battery/battery';
import { layerOf } from '../../room/geometry';
import type { SpeakerLevel, SpeakerLevels } from '../../room/levels';
import type { WiredSpeaker, Wiring, WiringSource } from '../../room/wiring';
import { useLayout } from '../../shell/useLayout';
import { WiringForm } from './WiringForm';
import type { Action } from './useAction';
import { formatDb, formatNumber } from './words';

/**
 * A row per speaker: a table, or on a phone a list with the rest behind each row. Where a speaker
 * plays is a button that opens its wiring below the row.
 */
export function SpeakerTable({
  layout,
  source,
  wiring,
  levels,
  batteries,
  selected,
  tone,
  enabled,
  action,
  onSelect,
  onTest,
}: {
  layout: Schemas['SpeakerLayout'];
  source: WiringSource;
  wiring: Wiring;
  levels: SpeakerLevels | undefined;
  batteries: Readonly<Record<string, Battery>> | undefined;
  selected: string | null;
  /** The speaker playing the test tone. */
  tone: string | null;
  enabled: boolean;
  action: Action;
  onSelect: (id: string) => void;
  onTest: (id: string | null) => void;
}) {
  const phone = useLayout() === 'phone';
  const [open, setOpen] = useState<string | null>(null);
  const layers = new Map(layout.speakers.map((s) => [s.id, layerOf(s)]));

  const toggle = (id: string) => {
    onSelect(id);
    setOpen(open === id ? null : id);
  };
  const form = (speaker: WiredSpeaker) => (
    <WiringForm
      key={speaker.id}
      speaker={speaker}
      source={source}
      action={action}
      enabled={enabled}
      onDone={() => {
        setOpen(null);
      }}
    />
  );
  const testButton = ({ id, name }: WiredSpeaker) => (
    <button
      type="button"
      className="button button--small"
      aria-label={tone === id ? `Stop the test tone on ${name}` : `Test ${name}`}
      disabled={!enabled}
      onClick={() => {
        onTest(tone === id ? null : id);
      }}
    >
      {tone === id ? 'Stop' : 'Test'}
    </button>
  );
  const level = (id: string) => (
    <Level level={levels?.[id]} layer={layers.get(id) ?? 'ear'} name={id} />
  );

  if (phone) {
    return (
      <ul className="room-list">
        {wiring.speakers.map((speaker) => {
          const { id, name, state, problem } = speaker;
          const silent = state === 'missing' || state === 'unwired';
          const battery = batteries?.[id];
          const trim = silent ? '—' : formatDb(speaker.trimDb);
          return (
            <li key={id} data-selected={selected === id ? '' : undefined}>
              <button
                type="button"
                className="room-list__row"
                aria-expanded={open === id}
                // With what is written in the row, in that order, for who presses it by voice.
                aria-label={[
                  name,
                  id,
                  shortWhere(speaker),
                  ...(battery ? [writeBattery(battery)] : []),
                  ...(silent ? [] : [trim]),
                  ...(battery ? [describeBattery(battery).toLowerCase()] : []),
                ].join(', ')}
                onClick={() => {
                  toggle(id);
                }}
              >
                <span className="room-list__id">{id}</span>{' '}
                <span className="room-list__where">
                  <span className={problem ? 'room-problem' : undefined}>
                    {shortWhere(speaker)}
                  </span>{' '}
                  <BatteryLevel battery={battery} />
                  {silent ? null : <span aria-hidden="true">{level(id)}</span>}
                </span>{' '}
                <span className="room-list__trim">{trim}</span>
              </button>
              {open === id ? (
                <div className="room-list__more">
                  {form(speaker)}
                  {silent ? null : testButton(speaker)}
                </div>
              ) : null}
            </li>
          );
        })}
      </ul>
    );
  }

  return (
    <table className="room-table">
      <thead>
        <tr>
          <th scope="col">Speaker</th>
          <th scope="col">Plays on</th>
          <th scope="col" className="room-table__number">
            Trim
          </th>
          <th scope="col" className="room-table__number">
            Delay
          </th>
          <th scope="col">Level</th>
          <th scope="col">
            <span className="visually-hidden">Test or fix</span>
          </th>
        </tr>
      </thead>
      <tbody>
        {wiring.speakers.map((speaker) => {
          const { id, name, state } = speaker;
          const silent = state === 'missing' || state === 'unwired';
          return (
            <Fragment key={id}>
              <tr data-selected={selected === id ? '' : undefined}>
                <th scope="row" title={name}>
                  {id}
                  <span className="visually-hidden">, {name}</span>
                </th>
                <td>
                  <button
                    type="button"
                    className="room-table__output"
                    aria-expanded={open === id}
                    onClick={() => {
                      toggle(id);
                    }}
                  >
                    <Where speaker={speaker} />
                  </button>
                  <BatteryLevel battery={batteries?.[id]} />
                </td>
                <td className="room-table__number">
                  {state === 'unwired' ? '—' : formatDb(speaker.trimDb)}
                </td>
                <td className="room-table__number">
                  {state === 'unwired' ? '—' : `${formatNumber(speaker.delayMs, 1)} ms`}
                </td>
                <td>{silent ? <span className="room-muted">—</span> : level(id)}</td>
                <td className="room-table__number">
                  {silent ? (
                    <button
                      type="button"
                      className="button button--small"
                      aria-label={`Fix ${name}`}
                      onClick={() => {
                        toggle(id);
                      }}
                    >
                      Fix
                    </button>
                  ) : (
                    testButton(speaker)
                  )}
                </td>
              </tr>
              {open === id ? (
                <tr className="room-table__form">
                  <td colSpan={6}>{form(speaker)}</td>
                </tr>
              ) : null}
            </Fragment>
          );
        })}
      </tbody>
    </table>
  );
}

/** "This computer · HDMI, channel 3", or first what is wrong with it. */
function Where({ speaker: { output, problem } }: { speaker: WiredSpeaker }) {
  if (!problem) return <span>{output}</span>;
  return (
    <span>
      <span className="room-problem">{problem}</span>
      {output ? ` · ${output}` : null}
    </span>
  );
}

/** The same for a narrow row: only what is wrong, and that something can be done about it. */
function shortWhere({ state, output, problem }: WiredSpeaker): string {
  if (!problem) return output;
  return state === 'missing' || state === 'unwired' ? `${problem} · tap to fix` : problem;
}

const FLOOR_DB = -60;

/** The meter's bar runs over the 60 dB that can be heard in a room. */
function Level({
  level,
  layer,
  name,
}: {
  level: SpeakerLevel | undefined;
  layer: string;
  name: string;
}) {
  const db = level && Math.max(FLOOR_DB, Math.min(0, level.db));
  const part = db === undefined ? 0 : 1 - db / FLOOR_DB;
  return (
    <span
      className={`room-level room-level--${layer}`}
      role="meter"
      aria-label={`Level of ${name}`}
      aria-valuemin={FLOOR_DB}
      aria-valuemax={0}
      aria-valuenow={Math.round(db ?? FLOOR_DB)}
      aria-valuetext={level && level.db > FLOOR_DB ? formatDb(Math.round(level.db)) : 'Silent'}
    >
      <span style={{ width: `${Math.round(part * 100)}%` }} />
    </span>
  );
}
