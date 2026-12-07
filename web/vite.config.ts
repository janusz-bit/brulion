import { fileURLToPath, URL } from 'node:url';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

const isTauri = Boolean(process.env.TAURI_ENV_PLATFORM);
const base = process.env.BRULION_BASE ?? '/';
const webRoot = fileURLToPath(new URL('.', import.meta.url));
const fontsDir = fileURLToPath(new URL('../assets/fonts/ui', import.meta.url));

export default defineConfig({
  base,
  clearScreen: false,
  plugins: [react()],
  resolve: {
    alias: {
      '@': fileURLToPath(new URL('./src', import.meta.url)),
      '@brulion-fonts': fontsDir,
    },
  },
  server: {
    port: 1420,
    strictPort: true,
    host: process.env.TAURI_DEV_HOST || false,
    fs: {
      allow: [webRoot, fontsDir],
    },
  },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: {
    target: isTauri ? ['es2022', 'safari16'] : 'es2022',
    sourcemap: true,
    assetsInlineLimit: 0,
    rollupOptions: {
      output: {
        manualChunks: {
          vendor: ['react', 'react-dom', 'zustand', 'lucide-react'],
        },
      },
    },
  },
});
