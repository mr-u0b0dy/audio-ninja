/**
 * What only the desktop app can do: the system's file dialog, files dropped on its window, and
 * opening the system's browser.
 */
interface DropPayload {
  type: 'enter' | 'over' | 'drop' | 'leave';
  paths?: string[];
}

interface Tauri {
  core: { invoke: (command: string, args?: Record<string, unknown>) => Promise<unknown> };
  webview: {
    getCurrentWebview: () => {
      onDragDropEvent: (handler: (event: { payload: DropPayload }) => void) => Promise<() => void>;
    };
  };
}

const tauri = (): Tauri | undefined => (window as { __TAURI__?: Tauri }).__TAURI__;

export const isDesktopApp = (): boolean => tauri() !== undefined;

/** The path of the file someone picks, or null. */
export async function pickFile(): Promise<string | null> {
  const path = await tauri()?.core.invoke('select_file');
  return typeof path === 'string' ? path : null;
}

/** A release's page in the system's browser. The window opens no other addresses. */
export async function openReleasePage(url: string): Promise<void> {
  await tauri()?.core.invoke('open_release_page', { url });
}

/**
 * The window takes file drops before the page sees them, and gives paths instead of files.
 * `onOver` says whether files are being held over it.
 */
export function followDrops(onOver: (over: boolean) => void, onDrop: (paths: string[]) => void) {
  let stopped = false;
  let stop: (() => void) | undefined;
  void tauri()
    ?.webview.getCurrentWebview()
    .onDragDropEvent(({ payload }) => {
      if (stopped) return;
      onOver(payload.type === 'enter' || payload.type === 'over');
      if (payload.type === 'drop' && payload.paths?.length) onDrop(payload.paths);
    })
    .then((off) => {
      if (stopped) off();
      else stop = off;
    });
  return () => {
    stopped = true;
    stop?.();
  };
}
