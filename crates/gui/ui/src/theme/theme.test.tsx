import { act, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';

import { applyTheme, loadTheme, THEME_STORAGE_KEY } from './theme';
import { ThemeProvider } from './ThemeProvider';
import { useTheme } from './useTheme';

describe('applyTheme', () => {
  it('sets data-theme for Light and Dark and removes it for System', () => {
    const root = document.createElement('html');
    applyTheme('dark', root);
    expect(root.dataset.theme).toBe('dark');
    applyTheme('light', root);
    expect(root.dataset.theme).toBe('light');
    applyTheme('system', root);
    expect(root.hasAttribute('data-theme')).toBe(false);
  });
});

describe('loadTheme', () => {
  it('falls back to System for missing, unknown or unreadable values', () => {
    expect(loadTheme(undefined)).toBe('system');
    expect(loadTheme({ getItem: () => 'sepia' })).toBe('system');
    expect(
      loadTheme({
        getItem: () => {
          throw new Error('blocked');
        },
      }),
    ).toBe('system');
    expect(loadTheme({ getItem: () => 'dark' })).toBe('dark');
  });
});

function Probe() {
  const { preference, setPreference } = useTheme();
  return (
    <button type="button" onClick={() => setPreference('dark')}>
      {preference}
    </button>
  );
}

describe('ThemeProvider', () => {
  beforeEach(() => {
    window.localStorage.clear();
    document.documentElement.removeAttribute('data-theme');
  });

  it('starts on System, then applies and remembers a choice', () => {
    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    );
    const button = screen.getByRole('button');
    expect(button).toHaveTextContent('system');
    expect(document.documentElement.hasAttribute('data-theme')).toBe(false);

    act(() => button.click());

    expect(button).toHaveTextContent('dark');
    expect(document.documentElement.dataset.theme).toBe('dark');
    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark');
  });

  it('restores a saved choice', () => {
    window.localStorage.setItem(THEME_STORAGE_KEY, 'light');
    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    );
    expect(screen.getByRole('button')).toHaveTextContent('light');
    expect(document.documentElement.dataset.theme).toBe('light');
  });
});
