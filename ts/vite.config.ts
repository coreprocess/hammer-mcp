// The dev server, the build and the unit tests of the web app. The dev server hands the API on to the console, so that
// the page and the API share one origin, as they do in production.

import process from 'node:process';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vitest/config';

const server = process.env.SERVER_URL ?? 'http://127.0.0.1:8080';
const proxy = { '/api': server, '/config.json': server };

export default defineConfig({
    plugins: [react()],
    // React and Fluent UI, which every page needs
    build: { chunkSizeWarningLimit: 900 },
    server: { host: '127.0.0.1', port: 5190, strictPort: true, proxy },
    test: { environment: 'node', include: ['src/**/*.test.ts'] },
});
