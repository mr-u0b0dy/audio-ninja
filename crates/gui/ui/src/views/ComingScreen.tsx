import type { ReactNode } from 'react';

import { EmptyState } from '../components/EmptyState';
import { View } from '../components/View';

/** For views that aren't built yet. Goes away with the last of them. */
export function ComingScreen({ title, children }: { title: string; children: ReactNode }) {
  return (
    <View title={title}>
      <EmptyState title="This screen isn’t ready yet">
        {children} Until then, use the <code>audio-ninja</code> command or the previous app in a
        browser.
      </EmptyState>
    </View>
  );
}
