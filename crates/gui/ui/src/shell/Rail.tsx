import { DaemonLink } from '../daemons/DaemonLink';
import { Icon } from '../components/Icon';
import { ENTRIES, RAIL } from './navigation';
import type { ShellViewId } from './navigation';
import { href } from './router';

/** The navigation beside the content. Collapsed, it shows icons, with labels on hover and focus. */
export function Rail({ view, collapsed }: { view: ShellViewId; collapsed: boolean }) {
  const link = (id: ShellViewId) => (
    <a
      key={id}
      className="rail__link"
      href={href(id)}
      aria-current={view === id ? 'page' : undefined}
    >
      {collapsed ? <Icon name={ENTRIES[id].icon} /> : null}
      <span className="rail__label">{ENTRIES[id].label}</span>
    </a>
  );
  return (
    <nav className={collapsed ? 'rail rail--collapsed' : 'rail'} aria-label="Views">
      {collapsed ? null : <p className="app-name rail__name">Audio Ninja</p>}
      {RAIL.map(link)}
      <span className="rail__gap" />
      {link('settings')}
      <DaemonLink compact={collapsed} />
    </nav>
  );
}
