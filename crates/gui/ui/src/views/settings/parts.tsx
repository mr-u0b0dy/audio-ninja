import { useId, useRef, useState } from 'react';
import type { ReactNode } from 'react';

import { ErrorBanner } from '../../components/ErrorBanner';
import type { Action } from '../room/useAction';

/** `#/settings/<name>` opens at it. */
export function Section({
  name,
  title,
  action,
  children,
}: {
  name: string;
  title: string;
  /** Its problem shows right under the title. */
  action?: Action;
  children: ReactNode;
}) {
  const id = `settings-${name}`;
  return (
    <section className="settings__section" aria-labelledby={id}>
      <h2 id={id} tabIndex={-1}>
        {title}
      </h2>
      {action?.problem ? (
        <ErrorBanner onDismiss={action.dismiss}>{action.problem}</ErrorBanner>
      ) : null}
      {children}
    </section>
  );
}

/** On or off, with what that means. */
export function Switch({
  label,
  detail,
  checked,
  disabled,
  onChange,
}: {
  label: string;
  detail?: ReactNode;
  checked: boolean;
  disabled: boolean;
  onChange: (on: boolean) => void;
}) {
  const id = useId();
  return (
    <div className="settings-switch">
      <span className="settings-switch__text">
        <label htmlFor={id}>{label}</label>
        {detail ? (
          <span id={`${id}-detail`} className="settings__hint">
            {detail}
          </span>
        ) : null}
      </span>
      <input
        id={id}
        type="checkbox"
        role="switch"
        checked={checked}
        disabled={disabled}
        aria-describedby={detail ? `${id}-detail` : undefined}
        onChange={(event) => {
          onChange(event.target.checked);
        }}
      />
    </div>
  );
}

/** Digits to type somewhere else, in two groups. */
export function PairingCode({ code }: { code: string }) {
  const half = Math.ceil(code.length / 2);
  return (
    <p className="settings__digits">
      {code.slice(0, half)}-{code.slice(half)}
    </p>
  );
}

/** Puts `text` on the clipboard, or selects it where the browser doesn't allow that. */
export function CopyCode({ text, what = 'code' }: { text: string; what?: string }) {
  const code = useRef<HTMLElement>(null);
  const [said, setSaid] = useState('');

  async function copy() {
    try {
      // Browsers have no clipboard for pages over plain HTTP.
      await navigator.clipboard.writeText(text);
      setSaid('Copied.');
    } catch {
      if (code.current) window.getSelection()?.selectAllChildren(code.current);
      setSaid('Selected: copy it from here.');
    }
  }

  return (
    <>
      <code ref={code} className="settings__code">
        {text}
      </code>
      <div className="settings__buttons">
        <button type="button" className="button" onClick={() => void copy()}>
          Copy {what}
        </button>
        <span role="status">{said}</span>
      </div>
    </>
  );
}
