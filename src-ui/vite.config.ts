import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
  plugins: [tailwindcss(), svelte()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ['**/src-tauri/**'],
    },
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    target: 'es2022',
    rollupOptions: {
      input: ['index.html', 'quick.html'],
      output: {
        manualChunks(id) {
          if (
            id.includes('node_modules') &&
            (id.includes('@codemirror') || id.includes('@lezer'))
          ) {
            return 'edit-mode';
          }
          return undefined;
        },
      },
    },
  },
});
