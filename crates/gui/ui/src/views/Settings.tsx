import { useEffect, useRef } from 'react';

import { View } from '../components/View';
import { useRoute } from '../shell/router';
import { useDaemons } from '../daemons/useDaemons';
import { AboutSection } from './settings/AboutSection';
import { AccessSection } from './settings/AccessSection';
import { AuracastSection } from './settings/AuracastSection';
import { DaemonsSection } from './settings/DaemonsSection';
import { LibrarySection } from './settings/LibrarySection';
import { OutputsSection } from './settings/OutputsSection';
import { ReceiversSection } from './settings/ReceiversSection';
import { SendspinSection } from './settings/SendspinSection';
import { SetupSection } from './settings/SetupSection';
import { ThemeSection } from './settings/ThemeSection';
import { UpdatesSection } from './settings/UpdatesSection';
import './settings/settings.css';

/**
 * One file per section in `settings/`. `#/settings/daemons` opens at the section whose heading has
 * the id `settings-daemons`. Home Assistant (E1) gets one when the daemon has it.
 */
export function Settings() {
  const [section] = useRoute().rest;
  // One list for the two sections that change it.
  const daemons = useDaemons();
  const sections = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!section) return;
    // Focus scrolls there too, and puts the keyboard and screen readers in the right place.
    sections.current?.querySelector<HTMLElement>(`#settings-${CSS.escape(section)}`)?.focus();
  }, [section]);

  return (
    <View title="Settings">
      <div ref={sections} className="settings">
        <DaemonsSection daemons={daemons} />
        <AccessSection key={daemons.current.address} daemons={daemons} />
        <ThemeSection />
        <OutputsSection />
        <AuracastSection />
        <SendspinSection />
        <ReceiversSection />
        <LibrarySection />
        <SetupSection />
        <UpdatesSection />
        <AboutSection />
      </div>
    </View>
  );
}
