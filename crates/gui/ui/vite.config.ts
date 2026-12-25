import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

// One build for every client: the Tauri desktop app, the daemon-served web UI
// (J9) and Android (K1). Relative asset paths work under all three.
export default defineConfig({
  base: './',
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    target: 'es2022',
  },
  test: {
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    css: true,
  },
});
