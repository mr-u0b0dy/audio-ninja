/** jsdom has no `matchMedia`; this one answers for a set width and for reduced motion. */
import { act } from '@testing-library/react';

let width = 1280;
let reducedMotion = false;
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
    if (this.media === '(prefers-reduced-motion: reduce)') return reducedMotion;
    const min = /min-width:\s*(\d+)px/.exec(this.media)?.[1];
    const max = /max-width:\s*(\d+)px/.exec(this.media)?.[1];
    if (min === undefined && max === undefined) return false;
    return width >= Number(min ?? 0) && width <= Number(max ?? Infinity);
  }
}

export function installMatchMedia(): void {
  width = 1280;
  reducedMotion = false;
  lists.clear();
  window.matchMedia = (media: string) => {
    const list = new FakeList(media);
    lists.add(list);
    return list as unknown as MediaQueryList;
  };
}

/** Before or after rendering; components follow. */
export function setWidth(next: number): void {
  width = next;
  tellAll();
}

export function setReducedMotion(next: boolean): void {
  reducedMotion = next;
  tellAll();
}

function tellAll(): void {
  act(() => {
    for (const list of lists) {
      const matches = list.evaluate();
      if (matches === list.matches) continue;
      list.matches = matches;
      list.dispatchEvent(new Event('change'));
    }
  });
}
