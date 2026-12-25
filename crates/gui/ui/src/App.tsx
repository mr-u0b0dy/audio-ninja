import './App.css';

/** The colour key: a mark in each state colour, labelled in --ink (usage.ts). */
const KEY = [
  { id: 'live', label: 'Live sound' },
  { id: 'height', label: 'Height' },
  { id: 'lfe', label: 'Subwoofer (LFE)' },
  { id: 'zone', label: 'Stereo zone' },
] as const;

/**
 * Placeholder for the app shell (J3). It shows that the tokens, font and theme
 * work in every client; it has no controls.
 */
export function App() {
  return (
    <main className="scaffold">
      <h1 className="scaffold__name">Audio Ninja</h1>
      <p className="scaffold__note">The new app starts here. Its screens are on the way.</p>
      <ul className="scaffold__key" aria-label="Colour key">
        {KEY.map(({ id, label }) => (
          <li key={id} className="scaffold__key-item">
            <span className={`scaffold__mark scaffold__mark--${id}`} aria-hidden="true" />
            {label}
          </li>
        ))}
      </ul>
    </main>
  );
}
