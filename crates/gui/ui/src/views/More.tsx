import { Icon } from '../components/Icon';
import { View } from '../components/View';
import { DaemonLink } from '../daemons/DaemonLink';
import { ENTRIES, IN_MORE } from '../shell/navigation';
import { href } from '../shell/router';
import './more.css';

/** The phone's fourth tab: the views without a tab of their own, under the daemon picker. */
export function More() {
  return (
    <View title="More">
      <div className="more-daemon">
        <DaemonLink />
      </div>
      <ul className="more">
        {IN_MORE.map((id) => (
          <li key={id}>
            <a className="more__link" href={href(id)}>
              <Icon name={ENTRIES[id].icon} />
              <span className="more__label">{ENTRIES[id].label}</span>
              <Icon name="forward" size={16} />
            </a>
          </li>
        ))}
      </ul>
    </View>
  );
}
