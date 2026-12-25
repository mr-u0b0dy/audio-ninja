import { useContext } from 'react';

import { ThemeContext } from './ThemeContext';
import type { ThemeState } from './ThemeContext';

export function useTheme(): ThemeState {
  const state = useContext(ThemeContext);
  if (!state) {
    throw new Error('useTheme must be used inside <ThemeProvider>');
  }
  return state;
}
