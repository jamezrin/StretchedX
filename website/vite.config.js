import { defineConfig } from 'vite'

// Relative paths, so the site works at a domain's root and in a folder.
export default defineConfig({ base: './', build: { chunkSizeWarningLimit: 900 } })
