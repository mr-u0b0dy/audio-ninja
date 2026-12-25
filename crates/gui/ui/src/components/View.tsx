import type { ReactNode } from 'react';

import './components.css';

/** The frame of a view: its title, what sits beside it (`actions`), and one column of content. */
export function View({
  title,
  actions,
  children,
}: {
  title: string;
  actions?: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="view">
      <header className="view__header">
        <h1>{title}</h1>
        {actions}
      </header>
      {children}
    </div>
  );
}
