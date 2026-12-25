import { render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';

import { App } from './App';

describe('App scaffold', () => {
  it('names the app and shows the colour key with text labels', () => {
    render(<App />);
    expect(screen.getByRole('heading', { level: 1, name: 'Audio Ninja' })).toBeInTheDocument();
    const key = screen.getByRole('list', { name: 'Colour key' });
    expect(
      within(key)
        .getAllByRole('listitem')
        .map((li) => li.textContent),
    ).toEqual(['Live sound', 'Height', 'Subwoofer (LFE)', 'Stereo zone']);
  });
});
