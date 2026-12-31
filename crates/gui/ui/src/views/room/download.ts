import { phoneApp } from '../../phone';

/** Give the user a file made here. */
export function downloadJson(name: string, content: unknown): void {
  download(name, JSON.stringify(content, null, 2) + '\n', 'application/json');
}

export function download(name: string, text: string, type: string): void {
  const phone = phoneApp();
  if (phone) {
    phone.save(name, type, text);
    return;
  }
  const blob = new Blob([text], { type });
  const url = URL.createObjectURL(blob);
  const link = document.createElement('a');
  link.href = url;
  link.download = name;
  link.click();
  // The download starts after this; without the pause some browsers find the address gone.
  setTimeout(() => {
    URL.revokeObjectURL(url);
  }, 10_000);
}
