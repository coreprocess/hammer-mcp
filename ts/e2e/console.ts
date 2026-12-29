// What the tests share: the console of `dev/server.sh` with its two pretended tenants.

import { expect, type Locator, type Page } from '@playwright/test';

export const TENANTS = ['north', 'south'] as const;

export const button = (scope: Page | Locator, name: string) => scope.getByRole('button', { name, exact: true });
/** The part of a page that belongs to one tenant. */
export const tenant = (page: Page, label: string) => page.getByRole('region', { name: label, exact: true });
export const row = (scope: Page | Locator, text: string) => scope.getByRole('row').filter({ hasText: text });

/** Calls a tool as the web app does. */
export async function call<T>(page: Page, name: string, tool: string, input: object): Promise<T> {
    const response = await page.request.post(`/api/hammers/${name}/tools/${tool}`, { data: input });
    expect(response.status(), await response.text()).toBe(200);
    return response.json();
}

/** Takes back what earlier tests left: every ban, and everything that was stopped. */
export async function reset(page: Page) {
    for (const name of TENANTS) {
        const { entries } = await call<{ entries: { ip: string }[] }>(page, name, 'list_bans', { page_size: 200 });
        if (entries.length > 0) {
            const ips = entries.map(({ ip }) => ip);
            await call(page, name, 'unban_ips', { ips, reason: 'a new test' });
        }
        await call(page, name, 'start', { all: true, reason: 'a new test' });
        const stopped = async () => (await call<{ total: number }>(page, name, 'list_stopped', {})).total;
        await expect.poll(stopped, { timeout: 20_000 }).toBe(0);
    }
}

/** Collects what goes wrong in the page, to be checked at the end of a test. */
export function watch(page: Page): Error[] {
    const errors: Error[] = [];
    page.on('pageerror', (error) => errors.push(error));
    return errors;
}
