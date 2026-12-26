/** Give the user a file made here. */
export function downloadJson(name: string, content: unknown): void {
  const blob = new Blob([JSON.stringify(content, null, 2) + '\n'], { type: 'application/json' });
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
