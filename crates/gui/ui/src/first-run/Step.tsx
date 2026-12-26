import type { ReactNode } from 'react';

/** One step: what to do on the left, the room it makes on the right. */
export function Step({
  title,
  intro,
  children,
  aside,
}: {
  title: string;
  intro: ReactNode;
  children: ReactNode;
  aside?: ReactNode;
}) {
  return (
    <div className="first-run__step">
      <div className="first-run__text">
        <h1>{title}</h1>
        <p className="first-run__intro">{intro}</p>
        {children}
      </div>
      {aside ? <div className="first-run__aside">{aside}</div> : null}
    </div>
  );
}
