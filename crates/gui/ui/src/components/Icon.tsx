/** Line icons on a 24 px grid. Decorative: the control they sit in carries the name. */
const PATHS = {
  play: <path d="M7 5l12 7-12 7z" fill="currentColor" stroke="none" />,
  pause: <path d="M6 5h4v14H6zM14 5h4v14h-4z" fill="currentColor" stroke="none" />,
  stop: <path d="M6 6h12v12H6z" fill="currentColor" stroke="none" />,
  previous: <path d="M6 5v14M19 5L9 12l10 7z" />,
  next: <path d="M18 5v14M5 5l10 7-10 7z" />,
  shuffle: <path d="M3 7h4l9 10h5M3 17h4l2.5-2.8M13 10.3L16 7h5M18 4l3 3-3 3M18 14l3 3-3 3" />,
  repeat: <path d="M4 12V9a2 2 0 0 1 2-2h14M17 4l3 3-3 3M20 12v3a2 2 0 0 1-2 2H4M7 14l-3 3 3 3" />,
  'repeat-one': (
    <path d="M4 12V9a2 2 0 0 1 2-2h14M17 4l3 3-3 3M20 12v3a2 2 0 0 1-2 2H4M7 14l-3 3 3 3M11 10.5l1.5-1v5" />
  ),
  sources: <path d="M4 6h16M4 12h16M4 18h10" />,
  room: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="1" />
      <circle cx="12" cy="12" r="2" />
    </>
  ),
  sound: (
    <>
      <path d="M6 4v3M6 11v9M12 4v9M12 17v3M18 4v1M18 9v11" />
      <circle cx="6" cy="9" r="2" />
      <circle cx="12" cy="15" r="2" />
      <circle cx="18" cy="7" r="2" />
    </>
  ),
  calibrate: (
    <>
      <rect x="9" y="3" width="6" height="11" rx="3" />
      <path d="M5 11a7 7 0 0 0 14 0M12 18v3" />
    </>
  ),
  health: <path d="M3 12h4l3-7 4 14 3-7h4" />,
  settings: (
    <>
      <circle cx="12" cy="12" r="3" />
      <path d="M12 3v3M12 18v3M3 12h3M18 12h3M5.6 5.6l2.2 2.2M16.2 16.2l2.2 2.2M18.4 5.6l-2.2 2.2M7.8 16.2l-2.2 2.2" />
    </>
  ),
  more: (
    <>
      <circle cx="5" cy="12" r="1.5" />
      <circle cx="12" cy="12" r="1.5" />
      <circle cx="19" cy="12" r="1.5" />
    </>
  ),
  forward: <path d="M9 6l6 6-6 6" />,
  back: <path d="M15 6l-6 6 6 6" />,
  add: <path d="M12 5v14M5 12h14" />,
  check: <path d="M5 13l4 4 10-10" />,
  close: <path d="M6 6l12 12M18 6L6 18" />,
  folder: <path d="M3 6h6l2 2h10v11H3z" />,
  artist: (
    <>
      <circle cx="12" cy="8" r="4" />
      <path d="M4 21c0-4.5 3.5-7 8-7s8 2.5 8 7" />
    </>
  ),
  album: (
    <>
      <circle cx="12" cy="12" r="9" />
      <circle cx="12" cy="12" r="2.5" />
    </>
  ),
  /** Something that can be dragged. */
  grip: <path d="M5 9h14M5 15h14" />,
} as const;
export type IconName = keyof typeof PATHS;

export function Icon({ name, size = 20 }: { name: IconName; size?: number }) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.8"
      aria-hidden="true"
    >
      {PATHS[name]}
    </svg>
  );
}
