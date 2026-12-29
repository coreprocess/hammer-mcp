import { expect, test } from '@playwright/test';
import { button, reset, row, tenant, watch } from './console.ts';

let errors: Error[] = [];

test.beforeEach(async ({ page }) => {
    errors = watch(page);
    await reset(page);
    await page.goto('/shutdown');
    await expect(page.getByText('Hammer hat hier nichts gestoppt.')).toHaveCount(2);
});

test.afterEach(() => expect(errors).toEqual([]));

test('a subscription is stopped at one tenant and started again', async ({ page }) => {
    const north = tenant(page, 'Tenant North');
    await button(north, 'Etwas stoppen').click();
    const dialog = page.getByRole('alertdialog');
    await expect(dialog).toContainText('Anwendungen von Tenant North stoppen?');
    // what the operator excluded is not even offered
    await expect(dialog.getByRole('checkbox')).toHaveCount(2);
    await expect(dialog).toContainText('2 × Container App, 1 × Job und 1 × Function App');
    // nothing can be stopped before something is chosen
    await expect(button(dialog, 'Stoppen')).toBeHidden();
    await dialog.getByRole('checkbox', { name: 'Alles in shop' }).check();
    await dialog.getByLabel('Grund').fill('Angriff auf den Shop');
    await button(dialog, 'Stoppen').click();
    await expect(page.getByText('4 Ressourcen werden gestoppt').first()).toBeVisible();
    await expect(dialog).toBeHidden();

    for (const name of ['shop', 'shop-admin', 'shop-export', 'shop-mail']) {
        const entry = north.getByRole('row').filter({
            has: page.getByRole('rowheader', { name: `${name} shop`, exact: true }),
        });
        await expect(entry).toContainText('Gestoppt', { timeout: 20_000 });
        await expect(entry).toContainText('Angriff auf den Shop');
    }
    await expect(north.getByRole('status')).toHaveText('4 Einträge');
    await expect(tenant(page, 'Tenant South')).toContainText('Hammer hat hier nichts gestoppt.');

    await button(north, 'Alles starten').click();
    await page.getByRole('alertdialog').getByLabel('Grund').fill('Angriff vorbei');
    await button(page.getByRole('alertdialog'), 'Starten').click();
    await expect(page.getByText('4 Ressourcen werden gestartet').first()).toBeVisible();
    await expect(north).toContainText('Hammer hat hier nichts gestoppt.', { timeout: 30_000 });

    await page.getByRole('tab', { name: 'Verlauf' }).click();
    const past = row(north, 'shop-export').first();
    await expect(past).toContainText('Wieder gestartet');
    await expect(past).toContainText('Angriff vorbei');
});

test('single resources are stopped, and what did not run is left alone', async ({ page }) => {
    const south = tenant(page, 'Tenant South');
    await button(south, 'Etwas stoppen').click();
    const dialog = page.getByRole('alertdialog');
    const portal = dialog
        .locator('div')
        .filter({ has: page.getByRole('checkbox', { name: 'Alles in portal' }) })
        .last();
    // a resource group with a name Hammer does not put into an address
    await expect(portal).toContainText('1 weitere kann Hammer nicht stoppen');
    await button(portal, 'Einzelne Ressourcen wählen').click();
    await dialog.getByRole('checkbox', { name: 'portal (Web App)' }).check();
    await dialog.getByRole('checkbox', { name: 'portal-old (Container App)' }).check();
    await dialog.getByLabel('Grund').fill('Wartung am Portal');
    await button(dialog, 'Stoppen').click();
    await expect(page.getByText('2 Ressourcen werden gestoppt').first()).toBeVisible();

    // only what ran is Hammer's to start again
    await expect(south.getByRole('status')).toHaveText('1 Eintrag', { timeout: 20_000 });
    await expect(row(south, 'portal')).toContainText('Gestoppt', { timeout: 20_000 });
    await button(south, 'portal starten').click();
    await page.getByRole('alertdialog').getByLabel('Grund').fill('Wartung fertig');
    await button(page.getByRole('alertdialog'), 'Starten').click();
    await expect(south).toContainText('Hammer hat hier nichts gestoppt.', { timeout: 30_000 });

    await page.getByRole('tab', { name: 'Verlauf' }).click();
    await expect(row(south, 'portal-old').first()).toContainText('Lief nicht, in Ruhe gelassen');
});

test('what Hammer cannot stop in a subscription is named', async ({ page }) => {
    const south = tenant(page, 'Tenant South');
    await button(south, 'Etwas stoppen').click();
    const dialog = page.getByRole('alertdialog');
    await dialog.getByRole('checkbox', { name: 'Alles in portal' }).check();
    await dialog.getByLabel('Grund').fill('Angriff auf das Portal');
    await button(dialog, 'Stoppen').click();
    const answer = page.getByRole('alertdialog');
    await expect(answer).toContainText('2 Ressourcen werden jetzt gestoppt.');
    await expect(answer).toContainText('Nicht gestoppt, wegen der Zeichen in der ID.');
    await expect(answer).toContainText('/resourcegroups/rg-süd/providers/microsoft.web/sites/portal-süd');
});

test('what a Hammer of a later version answers is shown as it came, and is no error', async ({ page }) => {
    const order = (name: string) => ({
        by: { name, kind: 'machine' },
        reason: 'Angriff',
        at: new Date().toISOString(),
    });
    const entry = {
        id: '/subscriptions/1/resourcegroups/rg/providers/p/t/store',
        name: 'store',
        kind: 'database',
        subscription_id: '1',
        subscription: 'shop',
        stop: order('Robot'),
        stop_again: order('Ada'),
        phase: 'paused',
        azure: 'frozen',
        runs_again: false,
    };
    const list = { entries: [entry], total: 1, page: 1, pages: 1 };
    await page.route('**/api/hammers/south/tools/list_stopped', (route) => route.fulfill({ json: list }));
    await page.reload();
    const south = tenant(page, 'Tenant South');
    const shown = row(south, 'store');
    for (const text of ['database', 'paused', 'frozen', 'Ada hat erneut um den Stopp gebeten.']) {
        await expect(shown).toContainText(text);
    }

    // a call that was carried out is told as such, also with a reason this page has no words for
    const answer = {
        accepted: [],
        already: [],
        unseen: ['/subscriptions/1/resourcegroups/rg/providers/p/t/hidden'],
        refused: [{ target: '/subscriptions/1/resourcegroups/rg/providers/p/t/dear', code: 'over_budget' }],
        skipped: [],
    };
    await page.route('**/api/hammers/south/tools/stop', (route) => route.fulfill({ json: answer }));
    await button(south, 'Etwas stoppen').click();
    const dialog = page.getByRole('alertdialog');
    await dialog.getByRole('checkbox', { name: 'Alles in portal' }).check();
    await dialog.getByLabel('Grund').fill('Angriff auf das Portal');
    await button(dialog, 'Stoppen').click();
    const told = page.getByRole('alertdialog');
    await expect(told).toContainText('Was daraus geworden ist');
    await expect(told).toContainText('Ihr Stand ist unbekannt.');
    await expect(told).toContainText('/providers/p/t/hidden');
    await expect(told).toContainText('/providers/p/t/dear: over_budget');
});

test('a tenant whose Hammer does not answer is named, and the other one works', async ({ page }) => {
    // what the console says when it cannot reach a Hammer
    const unreachable = { error: { message: 'This Hammer cannot be reached at the moment.' } };
    await page.route('**/api/hammers/south/**', (route) => route.fulfill({ status: 502, json: unreachable }));
    await page.reload();
    const south = tenant(page, 'Tenant South');
    await expect(south.getByRole('alert')).toContainText('Der Hammer dieses Tenants ist gerade nicht erreichbar.', {
        timeout: 15_000,
    });
    await expect(tenant(page, 'Tenant North')).toContainText('Hammer hat hier nichts gestoppt.');
    await page.getByRole('link', { name: 'Sperren' }).click();
    await expect(tenant(page, 'Tenant North')).toContainText('Es ist keine IP-Adresse gesperrt.');
    await expect(tenant(page, 'Tenant South').getByRole('alert')).toBeVisible({ timeout: 15_000 });
});
