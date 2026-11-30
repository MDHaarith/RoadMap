import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

export default defineConfig({
  plugins: [svelte()],
  base: './',
  clearScreen: false,
  envPrefix: ['VITE_', 'TAURI_'],
  server: { port: 5173, strictPort: true },
  build: {
    target: ['es2021', 'safari15'],
    // LayerChart alone is ~420 kB; give it and its d3 deps their own chunks so none passes 500 kB.
    rollupOptions: {
      output: {
        manualChunks: (id) =>
          id.includes('node_modules/layerchart/') ? 'layerchart'
          // svelte/reactivity is only used by these two; left alone it lands in layerchart and makes a chunk cycle.
          : /node_modules\/(@layerstack\/|svelte\/src\/reactivity\/)/.test(id) ? 'layerstack'
          : /node_modules\/(d3-|internmap|delaunator|robust-predicates)/.test(id) ? 'd3'
          : id.includes('node_modules/@dagrejs/') ? 'dagre'
          : undefined,
      },
    },
  },
});
