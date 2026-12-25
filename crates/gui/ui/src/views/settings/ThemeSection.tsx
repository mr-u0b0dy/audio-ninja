import type { ThemePreference } from '../../theme/theme';
import { useTheme } from '../../theme/useTheme';

const CHOICES: readonly { value: ThemePreference; label: string }[] = [
  { value: 'light', label: 'Light' },
  { value: 'dark', label: 'Dark' },
  { value: 'system', label: 'System' },
];

export function ThemeSection() {
  const { preference, setPreference } = useTheme();
  return (
    <section className="settings__section" aria-labelledby="settings-theme">
      <h2 id="settings-theme" tabIndex={-1}>
        Theme
      </h2>
      <div className="choices" role="radiogroup" aria-labelledby="settings-theme">
        {CHOICES.map(({ value, label }) => (
          <label key={value} className="choices__item">
            <input
              type="radio"
              name="theme"
              value={value}
              checked={preference === value}
              onChange={() => {
                setPreference(value);
              }}
            />
            {label}
          </label>
        ))}
      </div>
    </section>
  );
}
