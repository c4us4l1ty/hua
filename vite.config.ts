import { defineConfig } from 'vite';

// Hua dev server. Bound to 0.0.0.0 so the Arena preview proxy can reach it, and
// allowedHosts is open because the proxy host is dynamic.
export default defineConfig({
  root: 'web',
  server: {
    host: '0.0.0.0',
    port: 5173,
    strictPort: true,
    allowedHosts: true,
  },
  preview: {
    host: '0.0.0.0',
    port: 4173,
    strictPort: true,
    allowedHosts: true,
  },
  build: {
    outDir: '../dist',
    emptyOutDir: true,
    target: 'es2022',
  },
});
