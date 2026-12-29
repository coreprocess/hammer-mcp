// Runs against a server for development (`dev/server.sh`) that serves the built web app.

import process from 'node:process';
import { defineConfig, devices } from '@playwright/test';

export default defineConfig({
    testDir: 'e2e',
    timeout: 30_000,
    // one server, one list of bans
    workers: 1,
    forbidOnly: Boolean(process.env.CI),
    use: {
        ...devices['Desktop Chrome'],
        baseURL: process.env.WEB_URL ?? 'http://127.0.0.1:8080',
        locale: 'de-DE',
        actionTimeout: 5_000,
        trace: 'retain-on-failure',
    },
});
