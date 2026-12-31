import { useEffect, useRef, useState } from 'react';

import { phoneApp } from '../phone';
import { readPairingCode } from './pairingCode';
import type { PairingCode } from './pairingCode';
import { startScanner } from './scanner';
import type { ScanProblem } from './scanner';

/** The camera, until it sees Audio Ninja's code or someone closes it. */
export function ScanCode({
  onCode,
  onClose,
}: {
  onCode: (code: PairingCode) => void;
  onClose: () => void;
}) {
  const video = useRef<HTMLVideoElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const [problem, setProblem] = useState<ScanProblem | null>(null);
  const [other, setOther] = useState(false);
  const latest = useRef({ onCode, onClose });
  useEffect(() => {
    latest.current = { onCode, onClose };
  });

  useEffect(() => {
    heading.current?.focus();
    if (!video.current) return;
    const camera = video.current;
    const stop = startScanner(
      camera,
      (text) => {
        const code = readPairingCode(text);
        setOther(!code);
        if (!code) return;
        stop();
        latest.current.onCode(code);
      },
      setProblem,
    );
    // Not while Android asks about the camera, which can hide the app too.
    const onHide = () => {
      if (document.hidden && camera.srcObject) latest.current.onClose();
    };
    document.addEventListener('visibilitychange', onHide);
    return () => {
      document.removeEventListener('visibilitychange', onHide);
      stop();
    };
  }, []);

  return (
    <main className="connect">
      <h1 ref={heading} tabIndex={-1}>
        Scan the code
      </h1>
      <p className="connect__intro">
        On the computer, open Audio Ninja and go to Settings. Under “Phones and other computers”,
        press Show the code.
      </p>
      {problem ? (
        <p className="connect__problem" role="alert">
          {problem === 'refused'
            ? 'Audio Ninja may not use the camera. Allow it in Android’s settings, or type the code.'
            : 'The camera doesn’t work here. Type the code instead.'}
        </p>
      ) : (
        <video ref={video} className="connect__camera" aria-label="Camera" muted playsInline />
      )}
      <p className="connect__seen" role="status">
        {other ? 'That is another code. Scan the one in Audio Ninja’s settings.' : null}
      </p>
      <div className="connect__buttons">
        {problem === 'refused' ? (
          <button
            type="button"
            className="button"
            onClick={() => {
              phoneApp()?.openSettings();
            }}
          >
            Open Android’s settings
          </button>
        ) : null}
        <button type="button" className="button" onClick={onClose}>
          Type it instead
        </button>
      </div>
    </main>
  );
}
