import { fileURLToPath, URL } from 'node:url';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

export default defineConfig({
  plugins: [react()],
  define: {
    __BRULION_TAURI_BUILD__: false,
  },
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
      '@brulion-fonts': fileURLToPath(new URL('../assets/fonts/ui', import.meta.url)),
    },
  },
  test: {
    globals: true,
    environment: 'jsdom',
    pool: 'threads',
    include: ['src/**/*.test.ts', 'src/**/*.test.tsx'],
    setupFiles: ['./src/test/setup.ts'],
    css: false,
    // Full-<App /> jsdom tests lazy-load heavy views/modals and use 5-10s Testing Library queries.
    testTimeout: 20_000,
    hookTimeout: 20_000,
    // Keep worker count bounded on shared dev hosts and leave headroom for Vite transforms on 2-4 vCPU CI runners.
    maxWorkers: process.env.CI ? '50%' : 2,
  },
});
