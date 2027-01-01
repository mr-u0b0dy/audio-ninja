import { Fragment, useState } from 'react';

import { BatteryLevel } from '../../battery/BatteryLevel';
import { href } from '../../shell/router';
import { ms } from './health';
import type { HealthRow } from './health';

const NONE = '—';

const needsAttention = (row: HealthRow) => row.tone === 'attention' || row.trouble === 'battery';

function Status({ row }: { row: HealthRow }) {
  return (
    <>
      <span className={`health__status health__status--${row.tone}`}>{row.status}</span>
      {row.fix ? (
        <>
          {' '}
          <a className="health__fix" href={href('room')}>
            Fix<span className="visually-hidden"> {row.output} in Room</span>
          </a>
        </>
      ) : null}
      {row.battery ? ' ' : null}
      <BatteryLevel battery={row.battery} />
    </>
  );
}

function Details({ row }: { row: HealthRow }) {
  return (
    <dl className="health__details">
      {row.details.map(({ label, value }) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd className="tabular">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

/** Which rows are open. */
function useOpen() {
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const button = (row: HealthRow) => {
    const shown = open.has(row.key);
    return row.details.length ? (
      <button
        type="button"
        className="button button--small"
        aria-expanded={shown}
        aria-label={`Details of ${row.output}`}
        onClick={() => {
          const next = new Set(open);
          if (!next.delete(row.key)) next.add(row.key);
          setOpen(next);
        }}
      >
        Details
      </button>
    ) : null;
  };
  return { isOpen: (row: HealthRow) => open.has(row.key) && row.details.length > 0, button };
}

export function HealthTable({ rows }: { rows: readonly HealthRow[] }) {
  const { isOpen, button } = useOpen();
  return (
    <table className="health-table">
      <thead>
        <tr>
          <th scope="col">Output</th>
          <th scope="col">Speakers</th>
          <th scope="col">Latency</th>
          <th scope="col">Sync error</th>
          <th scope="col">Dropouts</th>
          <th scope="col">Status</th>
          <th scope="col">
            <span className="visually-hidden">Details</span>
          </th>
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => (
          <Fragment key={row.key}>
            <tr data-attention={needsAttention(row) || undefined}>
              <th scope="row">{row.output}</th>
              <td>{row.plays}</td>
              <td className="tabular">{row.latency ?? NONE}</td>
              <td className="tabular">{row.syncMs === null ? NONE : ms(row.syncMs)}</td>
              <td className="tabular">{row.dropouts ?? NONE}</td>
              <td>
                <Status row={row} />
              </td>
              <td className="health-table__more">{button(row)}</td>
            </tr>
            {isOpen(row) ? (
              <tr className="health-table__details">
                <td colSpan={7}>
                  <Details row={row} />
                </td>
              </tr>
            ) : null}
          </Fragment>
        ))}
      </tbody>
    </table>
  );
}

/** The same on a phone. */
export function HealthList({ rows }: { rows: readonly HealthRow[] }) {
  const { isOpen, button } = useOpen();
  return (
    <ul className="health-list" aria-label="Outputs">
      {rows.map((row) => {
        const numbers = [
          row.latency,
          row.syncMs === null ? null : `${ms(row.syncMs)} sync error`,
          row.dropouts === null ? null : `${row.dropouts} dropout${row.dropouts === 1 ? '' : 's'}`,
        ].filter(Boolean);
        return (
          <li key={row.key} data-attention={needsAttention(row) || undefined}>
            <div className="health-list__row">
              <div className="health-list__text">
                <span className="health-list__name">{row.output}</span>
                <span className="health-list__detail">{row.plays}</span>
                {numbers.length ? (
                  <span className="health-list__detail tabular">{numbers.join(' · ')}</span>
                ) : null}
                <span>
                  <Status row={row} />
                </span>
              </div>
              {button(row)}
            </div>
            {isOpen(row) ? <Details row={row} /> : null}
          </li>
        );
      })}
    </ul>
  );
}
