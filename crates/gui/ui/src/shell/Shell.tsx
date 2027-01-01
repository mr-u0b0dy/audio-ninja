import { useEffect, useRef } from 'react';

import { BatteryNotice } from '../battery/BatteryNotice';
import { Announcer } from './Announcer';
import { ConnectionBanner } from './ConnectionBanner';
import { MiniPlayer } from './MiniPlayer';
import { Rail } from './Rail';
import { Tabs } from './Tabs';
import { ENTRIES } from './navigation';
import type { ShellViewId } from './navigation';
import type { Route } from './router';
import { UpdateNotice } from '../updates/UpdateNotice';
import { useLayout } from './useLayout';
import { VIEWS } from './views';
import './shell.css';

/** What every view sits in: navigation, the daemon's status, the mini player. */
export function Shell({ route }: { route: Route & { view: ShellViewId } }) {
  const { view } = route;
  const layout = useLayout();
  const content = useRef<HTMLElement>(null);
  const { label } = ENTRIES[view];
  const Component = VIEWS[view];

  const shown = useRef(view);

  useEffect(() => {
    document.title = `${label} · Audio Ninja`;
    // The link that led here may have gone with the old view, and the keyboard's place with it.
    if (shown.current !== view && document.activeElement === document.body) {
      content.current?.focus();
    }
    shown.current = view;
  }, [view, label]);

  return (
    <div className={`shell shell--${layout}`}>
      <button
        type="button"
        className="button shell__skip"
        onClick={() => {
          content.current?.focus();
        }}
      >
        Skip to content
      </button>
      {layout === 'phone' ? null : <Rail view={view} collapsed={layout === 'tablet'} />}
      <div className="shell__column">
        <ConnectionBanner />
        <BatteryNotice />
        {/* Settings says it in full. */}
        {view === 'settings' ? null : <UpdateNotice />}
        {/* The key starts each view scrolled to its top. */}
        <main key={view} ref={content} className="shell__content" tabIndex={-1}>
          <Component />
        </main>
        {view === 'now-playing' ? null : <MiniPlayer phone={layout === 'phone'} />}
        {layout === 'phone' ? <Tabs view={view} /> : null}
      </div>
      <Announcer />
    </div>
  );
}
