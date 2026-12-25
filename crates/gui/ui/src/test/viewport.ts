/** jsdom has no `matchMedia`; this one answers `min-width` and `max-width` for a set width. */
import { act } from '@testing-library/react';

let width = 1280;
const lists = new Set<FakeList>();

class FakeList extends EventTarget {
  readonly media: string;
  matches: boolean;

  constructor(media: string) {
    super();
    this.media = media;
    this.matches = this.evaluate();
  }

  evaluate(): boolean {
    const min = /min-width:\s*(\d+)px/.exec(this.media)?.[1];
    const max = /max-width:\s*(\d+)px/.exec(this.media)?.[1];
    if (min === undefined && max === undefined) return false;
    return width >= Number(min ?? 0) && width <= Number(max ?? Infinity);
  }
}

export function installMatchMedia(): void {
  width = 1280;
  lists.clear();
  window.matchMedia = (media: string) => {
    const list = new FakeList(media);
    lists.add(list);
    return list as unknown as MediaQueryList;
  };
}

/** Before or after rendering; components follow. */
export function setWidth(next: number): void {
  act(() => {
    width = next;
    for (const list of lists) {
      const matches = list.evaluate();
      if (matches === list.matches) continue;
      list.matches = matches;
      list.dispatchEvent(new Event('change'));
    }
  });
}
