import { useEffect, useId, useRef, useState } from 'react';
import type { RefObject, SubmitEvent } from 'react';

import { useDaemonState, useDaemonStore } from '../api';
import { href } from '../shell/router';
import { useAction } from '../views/room/useAction';
import { LiveRoomPlan } from './LiveRoomPlan';
import type { Spot } from './geometry';
import { describePlace, seatAt } from './seats';
import './seats.css';

type Mode = 'show' | 'pick' | 'name' | 'remove';

/** The daemon's room, and where you sit in it: a tap centres the sound there. */
export function SeatedRoomPlan() {
  const store = useDaemonStore();
  const seats = useDaemonState((s) => s.seats);
  const { busy, problem, run, dismiss } = useAction();
  const [mode, setMode] = useState<Mode>('show');
  /** Where the dot is while a place is being chosen, until the daemon has it. */
  const [aim, setAim] = useState<Spot | null>(null);
  const change = useRef<HTMLButtonElement>(null);
  const back = useRef(false);

  // What was pressed is gone when a step ends: the keyboard goes on from where it began.
  useEffect(() => {
    if (mode === 'show' && back.current) change.current?.focus({ preventScroll: true });
    back.current = mode !== 'show';
  }, [mode]);

  // An older daemon has no seats, and without speakers there is no room.
  if (!seats?.available) return <LiveRoomPlan />;
  const { current, saved } = seats;
  const here = { x: current.right_m, y: current.front_m };
  const seat = saved.find((s) => s.id === current.id);
  const atMain = current.id === 'main';

  async function sit(body: { id: string } | { right_m: number; front_m: number }) {
    await run('change the seat', () => store.api.post('/seats/current', { body }));
    setMode('show');
    setAim(null);
  }
  function choose(spot: Spot) {
    const place = seatAt(spot);
    setAim(place);
    void sit({ right_m: place.x, front_m: place.y });
  }
  async function save(name: string) {
    if (await run('save the seat', () => store.api.post('/seats', { body: { name } }))) {
      setMode('show');
    }
  }
  async function remove(id: string) {
    await run('remove the seat', () => store.api.delete('/seats/{id}', { path: { id } }));
    setMode('show');
  }
  const leave = () => {
    dismiss();
    setAim(null);
    setMode('show');
  };

  const pick = mode === 'pick';
  return (
    <div className="seated-room">
      <LiveRoomPlan
        listener={aim ?? here}
        onPickSpot={pick ? choose : undefined}
        onAim={
          pick
            ? (spot) => {
                setAim(seatAt(spot, 0));
              }
            : undefined
        }
      />
      <section
        className="seats"
        aria-label="Where you sit"
        onKeyDown={(event) => {
          if (event.key === 'Escape' && mode !== 'show') leave();
        }}
      >
        {pick ? (
          <div className="seats__row">
            <p className="seats__ask seats__ask--short" role="status">
              Tap where you sit
              <span className="seats__keys">
                , or move the dot with the arrow keys and press Enter
              </span>
              .
            </p>
            {seat ? (
              <button
                type="button"
                className="button button--small"
                onClick={() => {
                  setAim(null);
                  setMode('remove');
                }}
              >
                Remove seat
              </button>
            ) : null}
            <button type="button" className="button button--small" onClick={leave}>
              Cancel
            </button>
          </div>
        ) : mode === 'name' ? (
          <NameForm busy={busy} onSave={(name) => void save(name)} onCancel={leave} />
        ) : mode === 'remove' && seat ? (
          <div className="seats__row" role="group" aria-label="Remove seat">
            <p className="seats__ask" role="alert">
              Remove “{seat.name}”? The sound stays where it is.
            </p>
            <button
              type="button"
              className="button button--small button--danger"
              disabled={busy}
              onClick={() => void remove(seat.id)}
            >
              Remove
            </button>
            <button type="button" className="button button--small" onClick={leave}>
              Keep
            </button>
          </div>
        ) : (
          <div className="seats__row">
            {atMain && saved.length === 0 ? null : (
              <ul className="seats__list" aria-label="Seats">
                <SeatButton
                  name="Main seat"
                  pressed={atMain}
                  busy={busy}
                  onPress={() => void sit({ id: 'main' })}
                />
                {saved.map(({ id, name }) => (
                  <SeatButton
                    key={id}
                    name={name}
                    pressed={id === current.id}
                    busy={busy}
                    onPress={() => void sit({ id })}
                  />
                ))}
              </ul>
            )}
            {current.id === null ? (
              <>
                <p className="seats__here">{describePlace(here)}</p>
                <button
                  type="button"
                  className="button button--small"
                  onClick={() => {
                    setMode('name');
                  }}
                >
                  Save seat
                </button>
              </>
            ) : null}
            <button
              ref={change}
              type="button"
              className="button button--small seats__change"
              onClick={() => {
                dismiss();
                setMode('pick');
              }}
            >
              Change seat
            </button>
          </div>
        )}
        {problem ? (
          <p className="seats__problem" role="alert">
            {problem}.
          </p>
        ) : null}
        {!seats.distances_set && (pick || !atMain) ? (
          <p className="seats__hint">
            Your layout has every speaker 1 m away.{' '}
            <a href={href('room')}>Set the real distances</a> first, or the sound will be off.
          </p>
        ) : null}
      </section>
    </div>
  );
}

function SeatButton({
  name,
  pressed,
  busy,
  onPress,
}: {
  name: string;
  pressed: boolean;
  busy: boolean;
  onPress: () => void;
}) {
  return (
    <li>
      <button
        type="button"
        className="button button--small"
        aria-pressed={pressed}
        disabled={busy}
        onClick={onPress}
      >
        {name}
      </button>
    </li>
  );
}

function NameForm({
  busy,
  onSave,
  onCancel,
}: {
  busy: boolean;
  onSave: (name: string) => void;
  onCancel: () => void;
}) {
  const id = useId();
  const [name, setName] = useState('');
  const field: RefObject<HTMLInputElement | null> = useRef(null);
  useEffect(() => {
    field.current?.focus({ preventScroll: true });
  }, []);
  function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (name.trim()) onSave(name.trim());
  }
  return (
    <form className="seats__row" onSubmit={submit}>
      <label htmlFor={id}>Name</label>
      <input
        ref={field}
        id={id}
        type="text"
        className="seats__name"
        maxLength={40}
        placeholder="Armchair"
        autoComplete="off"
        value={name}
        onChange={(event) => {
          setName(event.target.value);
        }}
      />
      <button
        type="submit"
        className="button button--small button--main"
        disabled={busy || !name.trim()}
      >
        Save
      </button>
      <button type="button" className="button button--small" onClick={onCancel}>
        Cancel
      </button>
    </form>
  );
}
