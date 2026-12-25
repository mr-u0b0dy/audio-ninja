import { useEffect, useRef } from 'react';

import { View } from '../components/View';
import { useRoute } from '../shell/router';
import { DaemonsSection } from './settings/DaemonsSection';
import { ThemeSection } from './settings/ThemeSection';
import './settings/settings.css';

/**
 * One file per section in `settings/`; J8 adds the rest. `#/settings/daemons` opens at the section
 * whose heading has the id `settings-daemons`.
 */
export function Settings() {
  const [section] = useRoute().rest;
  const sections = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!section) return;
    // Focus scrolls there too, and puts the keyboard and screen readers in the right place.
    sections.current?.querySelector<HTMLElement>(`#settings-${CSS.escape(section)}`)?.focus();
  }, [section]);

  return (
    <View title="Settings">
      <div ref={sections} className="settings">
        <DaemonsSection />
        <ThemeSection />
      </div>
    </View>
  );
}
