import type { ReactNode } from 'react';

import './components.css';

/** What went wrong and what to do. Screen readers say it when it appears. */
export function ErrorBanner({
  children,
  actions,
  onDismiss,
}: {
  children: ReactNode;
  actions?: ReactNode;
  onDismiss?: () => void;
}) {
  return (
    <div className="error-banner">
      <p role="alert">{children}</p>
      {actions}
      {onDismiss ? (
        <button type="button" className="button" onClick={onDismiss}>
          Dismiss
        </button>
      ) : null}
    </div>
  );
}
