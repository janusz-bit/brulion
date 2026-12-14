import { fileURLToPath, URL } from 'node:url';
import react from '@vitejs/plugin-react';
import { defineConfig, type Plugin } from 'vite';

const isTauri = Boolean(process.env.TAURI_ENV_PLATFORM);
const enableSourcemap = process.env.BRULION_SOURCEMAP === '1';
const base = process.env.BRULION_BASE ?? '/';
const wasmBuildId = (
  process.env.VITE_WASM_BUILD_ID ??
  process.env.BRULION_WASM_BUILD_ID ??
  ''
).trim();
const webRoot = fileURLToPath(new URL('.', import.meta.url));
const fontsDir = fileURLToPath(new URL('../assets/fonts/ui', import.meta.url));

function brulionBuildIdMetaPlugin(buildId: string): Plugin {
  return {
    name: 'brulion-build-id-meta',
    transformIndexHtml() {
      if (!buildId) {
        return [];
      }
      return [
        {
          tag: 'meta',
          attrs: { name: 'brulion-build-id', content: buildId },
          injectTo: 'head',
        },
      ];
    },
  };
}

export default defineConfig({
  base,
  clearScreen: false,
  plugins: [react(), brulionBuildIdMetaPlugin(wasmBuildId)],
  define: {
    __BRULION_TAURI_BUILD__: JSON.stringify(isTauri),
    __BRULION_WASM_BUILD_ID__: JSON.stringify(wasmBuildId),
  },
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
    sourcemap: enableSourcemap,
    assetsInlineLimit: 0,
    // Views and modals are code-split via React.lazy in AppShell; keep every emitted
    // chunk under the default 500 kB budget so Android WebView / WASM startup stays snappy.
    chunkSizeWarningLimit: 500,
    rollupOptions: {
      output: {
        manualChunks(id) {
          const normalizedId = id.replaceAll('\\', '/');
          if (normalizedId.includes('node_modules/@tauri-apps/')) {
            return 'vendor-tauri';
          }
          // Pure leaf data modules, loaded on demand (`loadLanguage`): one chunk per language,
          // so a start fetches and evaluates only the dictionary it shows.
          const dictionary = /\/src\/i18n\/(pl|en|de)\.ts$/.exec(normalizedId);
          if (dictionary) {
            return `i18n-${dictionary[1]}`;
          }
          if (normalizedId.endsWith('/src/components/brulionIconsData.ts')) {
            return 'brulion-icons';
          }
          if (
            id.includes('node_modules/react') ||
            id.includes('node_modules/scheduler') ||
            id.includes('node_modules/zustand')
          ) {
            return 'vendor-react';
          }
          if (id.includes('node_modules/lucide-react')) {
            return 'vendor-icons';
          }
          if (
            !isTauri &&
            (id.includes('/src/rpc/transports/mock.ts') ||
              id.includes('\\src\\rpc\\transports\\mock.ts'))
          ) {
            return 'mock-transport';
          }
          return undefined;
        },
      },
    },
  },
});
