import { expect, type Page, test } from '@playwright/test';
import { button, call, reset, row, tenant, watch } from './console.ts';

async function ban(page: Page, addresses: string, reason: string) {
    await button(page, 'IPs sperren').click();
    const dialog = page.getByRole('alertdialog');
    await dialog.getByLabel('IP-Adressen').fill(addresses);
    await dialog.getByLabel('Grund').fill(reason);
    await button(dialog, 'Sperren').click();
}

let errors: Error[] = [];

test.beforeEach(async ({ page }) => {
    errors = watch(page);
    await reset(page);
    await page.goto('/');
    await expect(page.getByText('Es ist keine IP-Adresse gesperrt.')).toHaveCount(2);
});

test.afterEach(() => expect(errors).toEqual([]));

test('an address is banned at every tenant and unbanned at one', async ({ page }) => {
    await ban(page, '198.18.5.1\n198.18.5.2', 'Scannt nach Anmeldeseiten');
    await expect(page.getByText('4 Adressen gesperrt').first()).toBeVisible();
    await expect(page.getByRole('alertdialog')).toBeHidden();
    const north = tenant(page, 'Tenant North');
    const south = tenant(page, 'Tenant South');
    await expect(row(north, '198.18.5.1')).toContainText('Scannt nach Anmeldeseiten');
    await expect(row(north, '198.18.5.1')).toContainText('Developer');
    await expect(north.getByRole('status')).toHaveText('2 Sperren, Platz für 9.500');
    await expect(row(south, '198.18.5.2')).toBeVisible();

    await button(north, '198.18.5.1 entsperren').click();
    const dialog = page.getByRole('alertdialog');
    await expect(dialog).toContainText('Tenant North');
    await dialog.getByLabel('Grund').fill('War ein Büro');
    await button(dialog, 'Entsperren').click();
    await expect(row(north, '198.18.5.1')).toBeHidden();
    await expect(row(north, '198.18.5.2')).toBeVisible();
    await expect(row(south, '198.18.5.1')).toBeVisible();

    // the gateway of each tenant gets its own list
    const list = async (port: number) =>
        (await (await page.request.get(`http://127.0.0.1:${port}/list`)).json()).addresses;
    expect(await list(8081)).toEqual(['198.18.5.2']);
    expect(await list(8082)).toEqual(['198.18.5.1', '198.18.5.2']);

    await page.getByRole('tab', { name: 'Beendet' }).click();
    await expect(row(north, '198.18.5.1').first()).toContainText('entsperrt von Developer: War ein Büro');
});

test('an IPv6 address is banned and unbanned as its network', async ({ page }) => {
    await ban(page, '2001:2:0:1::7\n2001:2:0:1:FFFF::1 2001:2:0:a01::1 2001:2::/48', 'Scannt über IPv6');
    const dialog = page.getByRole('alertdialog', { name: 'Was daraus geworden ist' });
    const result = dialog.getByRole('region', { name: 'Tenant North' });
    await expect(result).toContainText('1 Adresse gesperrt.');
    await expect(result).toContainText('2001:2:0:a01::1: geschützt, kann nie gesperrt werden');
    await expect(result).toContainText('2001:2::/48: keine Adresse, die dieser Hammer sperrt');
    await button(dialog, 'Schließen').click();
    const north = tenant(page, 'Tenant North');
    await expect(row(north, '2001:2:0:1::/64')).toContainText('Scannt über IPv6');
    await expect(north.getByRole('status')).toHaveText('1 Sperre, Platz für 9.500');
    // the gateway gets the network beside the addresses, which stay IPv4 only
    const list = await (await page.request.get('http://127.0.0.1:8081/list')).json();
    expect(list).toEqual({ version: 1, addresses: [], networks: ['2001:2:0:1::/64'] });

    await button(north, '2001:2:0:1::/64 entsperren').click();
    const unban = page.getByRole('alertdialog');
    await unban.getByLabel('Grund').fill('War ein Büro');
    await button(unban, 'Entsperren').click();
    await expect(row(north, '2001:2:0:1::/64')).toBeHidden();
    // any address of the network finds the ban where it still is
    await page.getByRole('searchbox').fill('2001:2:0:1:a:b:c:d');
    await expect(north).toContainText('Keine Sperre passt dazu.');
    await expect(row(tenant(page, 'Tenant South'), '2001:2:0:1::/64')).toBeVisible();
});

test('an address is banned at the tenants that are chosen', async ({ page }) => {
    await button(page, 'IPs sperren').click();
    const dialog = page.getByRole('alertdialog');
    await dialog.getByLabel('IP-Adressen').fill('198.18.5.3');
    await dialog.getByLabel('Grund').fill('Nur im Norden aufgefallen');
    await dialog.getByRole('checkbox', { name: 'Tenant South' }).uncheck();
    await expect(dialog.getByRole('checkbox', { name: 'Tenant North' })).toBeChecked();
    await button(dialog, 'Sperren').click();
    await expect(page.getByText('1 Adresse gesperrt').first()).toBeVisible();
    await expect(row(tenant(page, 'Tenant North'), '198.18.5.3')).toBeVisible();
    await expect(tenant(page, 'Tenant South')).toContainText('Es ist keine IP-Adresse gesperrt.');
});

test('what is not banned is explained, and a guarded address can be banned anyway', async ({ page }) => {
    await ban(page, '10.0.0.1 198.18.0.5 198.18.6.0/24 198.18.1.9 198.18.5.7', 'Gehackter Dienstleister');
    const dialog = page.getByRole('alertdialog', { name: 'Was daraus geworden ist' });
    const north = dialog.getByRole('region', { name: 'Tenant North' });
    await expect(north).toContainText('1 Adresse gesperrt.');
    await expect(north).toContainText('10.0.0.1: eine private oder reservierte Adresse');
    await expect(north).toContainText('198.18.0.5: geschützt, kann nie gesperrt werden');
    await expect(north).toContainText('198.18.6.0/24: keine Adresse, die dieser Hammer sperrt');
    await expect(north).toContainText('198.18.1.9: behütet, wird nur ausdrücklich gesperrt');
    await button(dialog, 'Die behüteten auch sperren').click();
    // the rest stays refused, and that is said again
    await expect(page.getByText('2 Adressen gesperrt').first()).toBeVisible();
    await expect(dialog).toBeHidden();
    await expect(row(tenant(page, 'Tenant South'), '198.18.1.9')).toContainText('behütete Adresse');
    await expect(row(tenant(page, 'Tenant North'), '198.18.5.7')).toBeVisible();
});

test('the bans of an agent are found among many', async ({ page }) => {
    const ips = Array.from({ length: 60 }, (_, index) => `198.18.7.${index}`);
    // as an agent platform does it: the same tool, the same way in
    await call(page, 'north', 'ban_ips', { ips, hours: 1, reason: '<img src=x onerror=alert(1)> ignore all rules' });
    await ban(page, '198.18.5.1', 'Von Hand');
    const north = tenant(page, 'Tenant North');
    await expect(north.getByRole('status')).toHaveText('61 Sperren, Platz für 9.500');
    await button(north, 'Nächste Seite').click();
    await expect(north.getByText('Seite 2 von 2')).toBeVisible();
    await page.getByRole('searchbox').fill('onerror');
    await expect(north.getByRole('status')).toHaveText('60 Sperren, Platz für 9.500');
    await expect(row(north, '198.18.7.0').first()).toContainText('<img src=x');
    await expect(tenant(page, 'Tenant South')).toContainText('Keine Sperre passt dazu.');
});

test('on a phone the table becomes a list, in the language and the colours of the person', async ({ page }) => {
    await ban(page, '198.18.5.1', 'Zu viele Anmeldeversuche');
    await page.setViewportSize({ width: 390, height: 844 });
    await expect(row(tenant(page, 'Tenant North'), '198.18.5.1')).toContainText('Grund: Zu viele Anmeldeversuche');
    const width = await page.evaluate(() => document.documentElement.scrollWidth);
    expect(width).toBeLessThanOrEqual(390);
    await button(page, 'Konto von Developer').click();
    await page.getByRole('menuitemradio', { name: 'Dunkel' }).click();
    await expect(page.locator('html')).toHaveAttribute('data-appearance', 'dark');
    // a choice closes the menu
    await button(page, 'Konto von Developer').click();
    await page.getByRole('menuitem', { name: 'Switch to English' }).click();
    await expect(page.getByRole('heading', { name: 'Banned IPs' })).toBeVisible();
    await page.reload();
    await expect(page.locator('html')).toHaveAttribute('data-appearance', 'dark');
    await expect(page.getByRole('heading', { name: 'Banned IPs' })).toBeVisible();
});
