import { useEffect, useId, useRef, useState } from 'react';
import type { SubmitEvent } from 'react';

import { inBrowser, parseAddress, useDaemonState, useDaemonStore } from '../api';
import { phoneApp } from '../phone';
import { href, navigate } from '../shell/router';
import { DaemonList } from './DaemonList';
import { hostOf, isThisComputer } from './known';
import { BAD_ADDRESS, explainPairing } from './pair';
import type { PairProblem } from './pair';
import { useDaemons } from './useDaemons';
import './daemons.css';

/**
 * The pairing screen: an address and a code. The app shows it when the daemon wants its code, and
 * at `#/connect` to add another daemon. What is typed is tried first, so a mistake never
 * disconnects the daemon in use. K2 adds the QR code. With `firstRun`, it is the first step of the
 * first setup, which goes on by itself once a daemon answers.
 */
export function Connect({ firstRun = false }: { firstRun?: boolean }) {
  const store = useDaemonStore();
  const daemons = useDaemons();
  const refused = useDaemonState((s) =>
    s.connection.phase === 'unauthorized' ? s.connection.error : null,
  );
  const [address, setAddress] = useState(() => (refused ? hostOf(store.daemon.address) : ''));
  const [code, setCode] = useState('');
  const [problem, setProblem] = useState<PairProblem | null>(() =>
    refused ? explainPairing(refused, store.daemon) : null,
  );
  const [trying, setTrying] = useState(false);
  const attempt = useRef<AbortController>(undefined);
  const addressField = useRef<HTMLInputElement>(null);
  const codeField = useRef<HTMLInputElement>(null);
  const id = useId();

  // On opening and after each failed try: straight to the field that needs a look.
  useEffect(() => {
    (problem?.field === 'code' ? codeField : addressField).current?.focus();
  }, [problem]);

  useEffect(
    () => () => {
      attempt.current?.abort();
    },
    [],
  );

  async function connect(event: SubmitEvent) {
    event.preventDefault();
    const parsed = parseAddress(address);
    if (!parsed) {
      setProblem({ ...BAD_ADDRESS });
      return;
    }
    // A code copied from a terminal can bring a line break or spaces along.
    const daemon = { address: parsed, token: code.replace(/\s/g, '') || null };
    const abort = new AbortController();
    attempt.current = abort;
    setTrying(true);
    try {
      await store.check(daemon, abort.signal);
    } catch (error) {
      if (abort.signal.aborted) return;
      setTrying(false);
      setProblem(explainPairing(error, daemon));
      return;
    }
    daemons.use(daemon);
    if (!firstRun) leave();
  }

  const problemId = `${id}-problem`;
  const field = (name: PairProblem['field'], hint: string) => ({
    'aria-invalid': problem?.field === name,
    'aria-describedby': problem?.field === name ? `${problemId} ${hint}` : hint,
  });

  return (
    <main className="connect">
      {firstRun ? null : <p className="app-name">Audio Ninja</p>}
      <h1>Connect to your speakers</h1>
      <p className="connect__intro">
        {phoneApp()
          ? 'Your phone and the computer running Audio Ninja need to be on the same Wi-Fi.'
          : 'This device and the computer running Audio Ninja need to be on the same network.'}
      </p>
      {firstRun && !refused && !inBrowser() && isThisComputer(store.daemon.address) ? (
        <p>
          Nothing answers on this computer. To play from here, start <code>audio-ninja-daemon</code>
          : this goes on by itself. Or connect to another computer that runs it.
        </p>
      ) : null}

      <form className="connect__form" noValidate onSubmit={(event) => void connect(event)}>
        {problem ? (
          <p id={problemId} className="connect__problem" role="alert">
            {problem.message}
          </p>
        ) : null}
        <div className="field">
          <label htmlFor={`${id}-address`}>Address</label>
          <input
            ref={addressField}
            id={`${id}-address`}
            value={address}
            inputMode="url"
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            placeholder="192.168.1.20"
            {...field('address', `${id}-address-hint`)}
            onChange={(event) => {
              setAddress(event.target.value);
            }}
          />
          <p id={`${id}-address-hint`} className="field__hint">
            The computer’s name or number on your network.
          </p>
        </div>
        <div className="field">
          <label htmlFor={`${id}-code`}>Code</label>
          <input
            ref={codeField}
            id={`${id}-code`}
            value={code}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            {...field('code', `${id}-code-hint`)}
            onChange={(event) => {
              setCode(event.target.value);
            }}
          />
          <p id={`${id}-code-hint`} className="field__hint">
            To see it, run <code>audio-ninja token show</code> on that computer.
            {phoneApp() ? null : ' For a daemon on this computer, leave it empty.'}
          </p>
        </div>
        <div className="connect__buttons">
          <button type="submit" className="button button--main" disabled={trying}>
            {trying ? 'Connecting…' : 'Connect'}
          </button>
          {refused || firstRun ? null : (
            <a className="button" href={href('settings', 'daemons')}>
              Cancel
            </a>
          )}
        </div>
      </form>

      {daemons.known.some((d) => d.address !== daemons.current.address) ? (
        <section className="connect__known" aria-labelledby={`${id}-known`}>
          <h2 id={`${id}-known`}>Your daemons</h2>
          <DaemonList daemons={daemons} {...(firstRun ? {} : { onUse: leave })} />
        </section>
      ) : null}
    </main>
  );
}

/** Off the pairing screen's own address, if that is what opened it. */
function leave() {
  navigate(href('now-playing'), { replace: true });
}
