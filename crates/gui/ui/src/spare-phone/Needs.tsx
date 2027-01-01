import type { PhoneStay } from '../phone';
import { needs } from './missing';

export function Needs({ now }: { now: PhoneStay }) {
  return (
    <ul className="spare-needs">
      {needs(now).map(({ title, why, button, onPress }) => (
        <li key={title} className="spare-needs__row">
          <p className="spare-needs__title">{title}</p>
          <p className="spare-needs__why">{why}</p>
          {button ? (
            <button type="button" className="button" onClick={onPress}>
              {button}
            </button>
          ) : null}
        </li>
      ))}
    </ul>
  );
}
