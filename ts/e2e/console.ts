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

/** What the console answers for a tool a Hammer does not have. */
const NO_SUCH_TOOL = 501;

/** Empties the list of a tenant and ends its alerts: the list first, so that nobody is told about the rest. */
async function quieten(page: Page, name: string) {
    const listed = await page.request.post(`/api/hammers/${name}/tools/list_recipients`, { data: {} });
    // a tenant without alerts has neither
    if (listed.status() === NO_SUCH_TOOL) {
        return;
    }
    expect(listed.status(), await listed.text()).toBe(200);
    const { recipients }: { recipients: { number: string }[] } = await listed.json();
    for (const { number } of recipients) {
        await call(page, name, 'remove_recipient', { number });
    }
    const { entries } = await call<{ entries: { key: string }[] }>(page, name, 'list_alerts', { page_size: 200 });
    for (const { key } of entries) {
        await call(page, name, 'end_alert', { key, reason: 'a new test' });
    }
}

/** Takes back what earlier tests left: every ban, everything that was stopped, the open alerts and who is told. */
export async function reset(page: Page) {
    for (const name of TENANTS) {
        await quieten(page, name);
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
