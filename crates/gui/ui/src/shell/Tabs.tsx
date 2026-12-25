import { Icon } from '../components/Icon';
import { ENTRIES, TABS, tabOf } from './navigation';
import type { ShellViewId } from './navigation';
import { href } from './router';

/** The phone's navigation, under the content. */
export function Tabs({ view }: { view: ShellViewId }) {
  return (
    <nav className="tabs" aria-label="Views">
      {TABS.map((id) => (
        <a
          key={id}
          className="tabs__link"
          href={href(id)}
          // "true", not "page", on More while one of its views is open.
          aria-current={view === id ? 'page' : tabOf(view) === id ? 'true' : undefined}
        >
          <span className="tabs__icon">
            <Icon name={ENTRIES[id].icon} />
          </span>
          {ENTRIES[id].label}
        </a>
      ))}
    </nav>
  );
}
