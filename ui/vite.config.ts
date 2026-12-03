import { defineConfig } from 'vitest/config';

// The interface is served from the root of whatever hosts it (the desktop shell, the Android
// app's asset server, a plain web server), so every path it loads is relative.
export default defineConfig({
  base: './',
  build: { target: 'es2022', sourcemap: false, assetsInlineLimit: 0 },
  server: { port: 5174, strictPort: true },
  test: { include: ['tests/**/*.test.ts'], environment: 'node' },
});
