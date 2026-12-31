import { useCallback, useLayoutEffect, useMemo, useState } from 'react';
import type { ReactNode } from 'react';

import { phoneApp } from '../phone';
import { browserStorage } from '../storage';
import { applyTheme, loadTheme, saveTheme } from './theme';
import type { ThemePreference } from './theme';
import { ThemeContext } from './ThemeContext';

/** The phone's own bars take the app's colours, now and when the system's theme changes. */
function paintPhone(preference: ThemePreference): (() => void) | undefined {
  const phone = phoneApp();
  if (!phone) return undefined;
  const system = window.matchMedia('(prefers-color-scheme: dark)');
  const paint = () => {
    const ground = getComputedStyle(document.documentElement).getPropertyValue('--ground').trim();
    phone.paint(ground, preference === 'system' ? system.matches : preference === 'dark');
  };
  paint();
  system.addEventListener('change', paint);
  return () => {
    system.removeEventListener('change', paint);
  };
}

export function ThemeProvider({ children }: { children: ReactNode }) {
  const [preference, setState] = useState<ThemePreference>(() => loadTheme(browserStorage()));

  useLayoutEffect(() => {
    applyTheme(preference);
    return paintPhone(preference);
  }, [preference]);

  const setPreference = useCallback((next: ThemePreference) => {
    saveTheme(browserStorage(), next);
    setState(next);
  }, []);

  const value = useMemo(() => ({ preference, setPreference }), [preference, setPreference]);
  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}
