import { useEffect, useId, useRef, useState } from 'react';
import type { SubmitEvent } from 'react';

import { inBrowser, parseAddress, useDaemonState, useDaemonStore } from '../api';
import type { DaemonConnection } from '../api';
import { phoneApp } from '../phone';
import { href, navigate } from '../shell/router';
import { DaemonList } from './DaemonList';
import { FoundDaemons } from './FoundDaemons';
import { ScanCode } from './ScanCode';
import { hostOf, isThisComputer } from './known';
import { BAD_ADDRESS, PairingFailed, connectAnywhere, explainPairing } from './pair';
import type { PairProblem } from './pair';
import type { PairingCode } from './pairingCode';
import { useDaemons } from './useDaemons';
import './daemons.css';

/**
 * The pairing screen: an address and a code. The app shows it when the daemon wants its code, and
 * at `#/connect` to add another daemon. What is typed is tried first, so a mistake never
 * disconnects the daemon in use. The Android app can scan both, and lists the daemons it finds. With
 * `firstRun`, it is the first step of the first setup, which goes on by itself once a daemon answers.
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
    refused ? explainPairing(refused, { ...store.daemon, notTyped: true }) : null,
  );
  const [trying, setTrying] = useState(false);
  const [scanning, setScanning] = useState(false);
  const attempt = useRef<AbortController>(undefined);
  const addressField = useRef<HTMLInputElement>(null);
  const codeField = useRef<HTMLInputElement>(null);
  const id = useId();

  // On opening and after each failed try: straight to the field that needs a look.
  useEffect(() => {
    // On a phone, scanning comes first.
    if (!problem && phoneApp()) return;
    (problem?.field === 'code' ? codeField : addressField).current?.focus();
  }, [problem]);

  useEffect(
    () => () => {
      attempt.current?.abort();
    },
    [],
  );

  const check = (daemon: DaemonConnection, signal: AbortSignal) => store.check(daemon, signal);
  const one = ({ address: only, token }: DaemonConnection) => ({ addresses: [only], token });

  async function connect(event: SubmitEvent) {
    event.preventDefault();
    const parsed = parseAddress(address);
    if (!parsed) {
      setProblem({ ...BAD_ADDRESS });
      return;
    }
    // A code copied from a terminal can bring a line break or spaces along.
    const daemon = { address: parsed, token: code.replace(/\s/g, '') || null };
    await attemptTo((signal) => connectAnywhere(check, one(daemon), signal));
  }

  /** Goes on with the daemon that `reach` answers, or says why there is none. */
  async function attemptTo(
    reach: (signal: AbortSignal) => Promise<DaemonConnection>,
    notTyped = false,
  ) {
    const abort = new AbortController();
    attempt.current?.abort();
    attempt.current = abort;
    setTrying(true);
    try {
      const daemon = await reach(abort.signal);
      if (abort.signal.aborted) return;
      daemons.use(daemon);
      if (!firstRun) leave();
    } catch (error) {
      if (abort.signal.aborted) return;
      setTrying(false);
      if (!(error instanceof PairingFailed)) throw error;
      setAddress(hostOf(error.daemon.address));
      setProblem(explainPairing(error.cause, { ...error.daemon, notTyped }));
    }
  }

  // Android's back button closes the camera, like a page of its own.
  function scan() {
    window.history.pushState(null, '');
    window.addEventListener(
      'popstate',
      () => {
        setScanning(false);
      },
      { once: true },
    );
    setProblem(null);
    setScanning(true);
  }

  async function scanned(pairing: PairingCode) {
    const closed = new Promise((resolve) => {
      window.addEventListener('popstate', resolve, { once: true });
    });
    window.history.back();
    // Before going anywhere else, or that would be undone.
    await closed;
    await attemptTo((signal) => connectAnywhere(check, pairing, signal), true);
  }

  if (scanning) {
    return (
      <ScanCode
        onCode={(pairing) => void scanned(pairing)}
        onClose={() => {
          window.history.back();
        }}
      />
    );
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

      {phoneApp() ? (
        <>
          <div className="connect__buttons">
            <button type="button" className="button button--main" disabled={trying} onClick={scan}>
              Scan the code
            </button>
          </div>
          <FoundDaemons
            known={daemons.known}
            onPick={(daemon) => {
              setAddress(hostOf(daemon.address));
              setProblem(null);
              if (daemon.token) {
                void attemptTo((signal) => connectAnywhere(check, one(daemon), signal), true);
              } else {
                codeField.current?.focus();
              }
            }}
          />
          <h2>Or type it</h2>
        </>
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
            It’s in Settings on that computer, or run <code>audio-ninja token show</code> there.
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
