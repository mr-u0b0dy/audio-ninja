import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';

import { Icon } from '../../components/Icon';
import type { IconName } from '../../components/Icon';

/** A name with a line about it, and buttons at the end. With `onPress` the text is a button too. */
export function Row({
  title,
  detail,
  tone = 'quiet',
  icon,
  press,
  children,
}: {
  title: string;
  detail: string;
  tone?: 'quiet' | 'live' | 'problem';
  icon?: IconName;
  press?: { label: string; onPress: () => void; disabled?: boolean };
  children?: ReactNode;
}) {
  const text = (
    <>
      {icon ? <Icon name={icon} size={18} /> : null}
      <span className="source-row__text">
        {/* With a space, so that what is seen can be found in what is said ("Play Title, detail"). */}
        <span className="source-row__title">{title}</span>{' '}
        <span className={`source-row__detail source-row__detail--${tone}`}>{detail}</span>
      </span>
    </>
  );
  return (
    <>
      {press ? (
        <button
          type="button"
          className="source-row__main"
          aria-label={`${press.label}, ${detail}`}
          disabled={press.disabled}
          onClick={press.onPress}
        >
          {text}
        </button>
      ) : (
        <div className="source-row__main">{text}</div>
      )}
      {children}
    </>
  );
}

export function IconButton({
  icon,
  label,
  disabled,
  onPress,
}: {
  icon: IconName;
  label: string;
  disabled?: boolean;
  onPress: () => void;
}) {
  return (
    <button
      type="button"
      className="icon-button"
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={onPress}
    >
      <Icon name={icon} size={18} />
    </button>
  );
}

const SHOWN_MS = 2000;

/** Adds something to the queue or a playlist, and shows for a moment that it did: that may be out of sight. */
export function AddButton({
  title,
  to = 'the queue',
  disabled,
  onAdd,
}: {
  title: string;
  to?: string;
  disabled?: boolean;
  onAdd: () => Promise<boolean>;
}) {
  const [added, setAdded] = useState(false);
  useEffect(() => {
    if (!added) return;
    const timer = setTimeout(() => {
      setAdded(false);
    }, SHOWN_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [added]);
  return (
    <>
      <IconButton
        icon={added ? 'check' : 'add'}
        label={`Add ${title} to ${to}`}
        disabled={disabled ?? false}
        onPress={() => void onAdd().then(setAdded)}
      />
      <span className="visually-hidden" role="status">
        {added ? `${title} added to ${to}` : ''}
      </span>
    </>
  );
}
