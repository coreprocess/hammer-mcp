import { expect, type Page, test } from '@playwright/test';
import { button, call, reset, row, tenant, watch } from './console.ts';

// numbers that belong to nobody
const ADA = { name: 'Ada Lovelace', number: '+447700900101' };
const BEN = { name: 'Ben', number: '+447700900102' };

const view = (page: Page, name: string) => page.getByRole('tab', { name, exact: true });

let errors: Error[] = [];

test.beforeEach(async ({ page }) => {
    errors = watch(page);
    await reset(page);
    await page.goto('/alerts');
    await expect(tenant(page, 'Tenant North')).toContainText('Es ist kein Alarm offen.');
});

test.afterEach(() => expect(errors).toEqual([]));

test('somebody is put on the list, gets a test, and is told about an alert and its end', async ({ page }) => {
    // the alerts of earlier runs are past, and each run has its own
    const key = `CASE-${Date.now()}`;
    const north = tenant(page, 'Tenant North');
    await expect(north).toContainText('Auf der Liste steht niemand: Ein Alarm erreicht kein Telefon.');

    await view(page, 'Empfänger').click();
    await expect(north).toContainText('Auf der Liste steht niemand.');
    await button(north, 'Empfänger hinzufügen').click();
    const adding = page.getByRole('alertdialog');
    await adding.getByLabel('Name').fill(ADA.name);
    await adding.getByLabel('Mobilnummer').fill('+44 7700 900101');
    // the other tenant has no alerts, so there is no second list to change
    await expect(adding.getByRole('checkbox')).toHaveCount(0);
    await button(adding, 'Hinzufügen').click();
    await expect(page.getByText('Ada Lovelace hinzugefügt').first()).toBeVisible();
    const ada = row(north, ADA.name);
    await expect(ada).toContainText(ADA.number);
    await expect(ada).toContainText('Developer');
    await expect(ada).toContainText('Noch keine');
    await expect(north.getByRole('status')).toHaveText('1 Empfänger, höchstens 20');

    await button(north, 'Probe-SMS an Ada Lovelace senden').click();
    const testing = page.getByRole('alertdialog');
    await expect(testing).toContainText(`${ADA.number} bekommt eine SMS`);
    await button(testing, 'Senden').click();
    await expect(page.getByText('Die Probe-SMS an Ada Lovelace ist unterwegs').first()).toBeVisible();
    // the development server writes each SMS into a file and calls that delivered
    await expect(ada).toContainText('Probe: zugestellt', { timeout: 20_000 });

    await view(page, 'Offen').click();
    await expect(north).toContainText('1 Person steht auf der Liste.');
    await button(north, 'Alarm auslösen').click();
    const opening = page.getByRole('alertdialog');
    await expect(opening).toContainText('Alarm bei Tenant North auslösen?');
    const text = 'Angriff auf den Shop: Bitte entscheiden, ob wir alles stoppen.';
    await opening.getByLabel('Schlüssel').fill(key);
    await opening.getByRole('textbox', { name: 'Text', exact: true }).fill(text);
    await expect(opening).toContainText(`${text.length} von 300 Zeichen`);
    await opening.getByLabel('Grund').fill('Viele fehlgeschlagene Anmeldungen');
    await button(opening, 'Alarmieren').click();
    await expect(page.getByText(`Alarm ${key} ausgelöst`).first()).toBeVisible();
    await expect(opening).toBeHidden();
    const alert = row(north, key);
    for (const shown of [text, 'Developer', 'Viele fehlgeschlagene Anmeldungen']) {
        await expect(alert).toContainText(shown);
    }
    await expect(alert).toContainText('1 von 1 zugestellt', { timeout: 20_000 });
    await expect(north.getByRole('status')).toHaveText('1 offener Alarm');

    await button(north, `${key} beenden`).click();
    const ending = page.getByRole('alertdialog');
    await expect(ending).toContainText('Tenant North');
    await ending.getByLabel('Grund').fill('War ein Lasttest');
    await button(ending, 'Beenden').click();
    await expect(page.getByText(`Alarm ${key} beendet`).first()).toBeVisible();
    await expect(north).toContainText('Es ist kein Alarm offen.');

    await view(page, 'Beendet').click();
    const past = row(north, key);
    for (const shown of [text, 'War ein Lasttest', 'Alarm: 1 von 1 zugestellt']) {
        await expect(past).toContainText(shown);
    }
    await expect(past).toContainText('Ende: 1 von 1 zugestellt', { timeout: 20_000 });

    await view(page, 'Empfänger').click();
    await expect(ada).toContainText('Ende eines Alarms: zugestellt');
    await button(north, 'Ada Lovelace entfernen').click();
    const removing = page.getByRole('alertdialog');
    await expect(removing).toContainText(`${ADA.number} bekommt keine SMS von Tenant North mehr.`);
    await button(removing, 'Entfernen').click();
    await expect(page.getByText('Ada Lovelace entfernt').first()).toBeVisible();
    await expect(north).toContainText('Auf der Liste steht niemand.');
});

test('an alert nobody was told about says so, is opened again, and ends without an SMS', async ({ page }) => {
    const key = `CASE-${Date.now()}`;
    const north = tenant(page, 'Tenant North');
    const open = async (text: string) => {
        await button(north, 'Alarm auslösen').click();
        const opening = page.getByRole('alertdialog');
        await opening.getByLabel('Schlüssel').fill(key);
        await opening.getByRole('textbox', { name: 'Text', exact: true }).fill(text);
        await opening.getByLabel('Grund').fill('Viele fehlgeschlagene Anmeldungen');
        await button(opening, 'Alarmieren').click();
    };
    const end = async () => {
        await button(north, `${key} beenden`).click();
        const ending = page.getByRole('alertdialog');
        await ending.getByLabel('Grund').fill('War ein Lasttest');
        return ending;
    };

    // nobody is on the list
    await open('Angriff auf den Shop');
    const answer = page.getByRole('alertdialog', { name: 'Was daraus geworden ist' });
    for (const shown of [
        'Der Alarm ist offen.',
        'Niemand erfährt es per SMS: Auf der Liste steht niemand.',
        'Löse ihn mit demselben Schlüssel noch einmal aus, sobald das behoben ist: Dann wird er gesendet.',
    ]) {
        await expect(answer).toContainText(shown);
    }
    await button(answer, 'Schließen').click();
    await expect(row(north, key)).toContainText('Nicht gesendet, auf der Liste stand niemand');

    // with somebody on the list the same key is sent, and then it is an alert like any other
    await call(page, 'north', 'add_recipient', ADA);
    await open('Angriff auf den Shop, bitte kommen');
    await expect(page.getByText(`Alarm ${key} ausgelöst`).first()).toBeVisible();
    await expect(row(north, key)).toContainText('Angriff auf den Shop, bitte kommen');
    await expect(row(north, key)).toContainText('1 von 1 zugestellt', { timeout: 20_000 });
    await expect(north.getByRole('status')).toHaveText('1 offener Alarm');
    const told = await end();
    await expect(told).toContainText('bekommen eine SMS, dass er vorbei ist');
    await button(told, 'Beenden').click();
    await expect(
        page.getByText(`Alarm ${key} beendet. Die Personen auf der Liste erfahren es per SMS.`).first()
    ).toBeVisible();

    // what nobody heard of ends without a word
    await call(page, 'north', 'remove_recipient', { number: ADA.number });
    await open('Noch ein Angriff');
    await button(page.getByRole('alertdialog', { name: 'Was daraus geworden ist' }), 'Schließen').click();
    const untold = await end();
    await expect(untold).toContainText(
        'Von diesem Alarm hat niemand erfahren, deshalb erfährt auch niemand, dass er vorbei ist.'
    );
    await button(untold, 'Beenden').click();
    const quiet = `Alarm ${key} beendet. Von ihm hatte niemand erfahren, deshalb wurde keine SMS gesendet.`;
    await expect(page.getByText(quiet).first()).toBeVisible();
    await view(page, 'Beendet').click();
    // the key was used twice in this test, and the text in earlier runs
    const past = row(north, key).filter({ hasText: 'Noch ein Angriff' });
    await expect(past).toContainText('Alarm: Nicht gesendet, auf der Liste stand niemand');
    await expect(past).not.toContainText('Ende:');
});

test('a tenant without alerts says so, and that is no error', async ({ page }) => {
    const south = tenant(page, 'Tenant South');
    for (const name of ['Offen', 'Beendet', 'Empfänger']) {
        await view(page, name).click();
        await expect(south).toContainText('Bei diesem Tenant sind keine Alarme eingerichtet.');
        // nothing can be asked of it
        await expect(south.getByRole('button')).toHaveCount(0);
        await expect(page.getByRole('alert')).toHaveCount(0);
    }
});

test('a stop and a start say whether the people on the list are told', async ({ page }) => {
    await page.goto('/shutdown');
    const north = tenant(page, 'Tenant North');
    await button(north, 'Etwas stoppen').click();
    const stopping = page.getByRole('alertdialog');
    await stopping.getByRole('checkbox', { name: 'Alles in shop' }).check();
    await stopping.getByLabel('Grund').fill('Angriff auf den Shop');
    await button(stopping, 'Stoppen').click();
    const untold = '4 Ressourcen werden gestoppt. Niemand erfährt es per SMS: Auf der Liste steht niemand.';
    await expect(page.getByText(untold).first()).toBeVisible();
    await expect(north.getByRole('status')).toHaveText('4 Einträge');

    await call(page, 'north', 'add_recipient', ADA);
    await button(north, 'Alles starten').click();
    await page.getByRole('alertdialog').getByLabel('Grund').fill('Angriff vorbei');
    await button(page.getByRole('alertdialog'), 'Starten').click();
    const told = '4 Ressourcen werden gestartet. Die Personen auf der Liste erfahren es per SMS.';
    await expect(page.getByText(told).first()).toBeVisible();

    // a tenant that tells nobody says nothing about it
    const south = tenant(page, 'Tenant South');
    await button(south, 'Etwas stoppen').click();
    await stopping.getByRole('checkbox', { name: 'Alles in portal' }).check();
    await stopping.getByLabel('Grund').fill('Angriff auf das Portal');
    await button(stopping, 'Stoppen').click();
    await expect(page.getByText('2 Ressourcen werden gestoppt', { exact: true }).first()).toBeVisible();
    const answer = page.getByRole('alertdialog');
    await expect(answer).toContainText('2 Ressourcen werden jetzt gestoppt.');
    await expect(answer).not.toContainText('SMS');
});

test('a list that is not for this sign-in is no error, and the alerts are still shown', async ({ page }) => {
    // what the console passes on when the Hammer refuses the call
    const refusal = { error: { message: 'Your sign-in lacks the role Hammer.Recipients.' } };
    await page.route('**/api/hammers/north/tools/list_recipients', (route) =>
        route.fulfill({ status: 422, json: refusal })
    );
    await view(page, 'Empfänger').click();
    const north = tenant(page, 'Tenant North');
    await expect(north).toContainText(
        'Mit deiner Anmeldung darfst du nicht sehen, wer auf der Liste dieses Tenants steht.'
    );
    await expect(north).toContainText('Your sign-in lacks the role Hammer.Recipients.');
    await expect(north.getByRole('button')).toHaveCount(0);
    await expect(page.getByRole('alert')).toHaveCount(0);
    await view(page, 'Offen').click();
    await expect(north).toContainText('Es ist kein Alarm offen.');
    await expect(button(north, 'Alarm auslösen')).toBeVisible();
});

test('lists that differ are named, and a change is carried to every tenant that has alerts', async ({ page }) => {
    await call(page, 'north', 'add_recipient', ADA);
    // as if the other tenant had alerts, too, with another list
    const who = { name: 'Developer', kind: 'person' };
    const ben = { id: 1, ...BEN, added_by: who, added_at: new Date().toISOString() };
    await page.route('**/api/hammers/south/tools/list_recipients', (route) =>
        route.fulfill({ json: { recipients: [ben], capacity: 20 } })
    );
    await page.route('**/api/hammers/south/tools/add_recipient', (route) =>
        route.fulfill({ json: { outcome: 'already', id: 1, name: 'Ben' } })
    );
    const full = { error: { message: 'The list is full: it holds at most 20 recipients.' } };
    await page.route('**/api/hammers/south/tools/remove_recipient', (route) =>
        route.fulfill({ status: 422, json: full })
    );
    await view(page, 'Empfänger').click();
    const north = tenant(page, 'Tenant North');
    await expect(north).toContainText('Diese Liste weicht von der von Tenant South ab.');
    await expect(north).toContainText(`Fehlt hier: ${BEN.name} (${BEN.number})`);
    await expect(north).toContainText(`Fehlt bei Tenant South: ${ADA.name} (${ADA.number})`);
    await expect(tenant(page, 'Tenant South')).toContainText(`Fehlt hier: ${ADA.name} (${ADA.number})`);

    await button(north, 'Empfänger hinzufügen').click();
    const adding = page.getByRole('alertdialog');
    await adding.getByLabel('Name').fill('Benjamin');
    await adding.getByLabel('Mobilnummer').fill(BEN.number);
    const everywhere = adding.getByRole('checkbox', { name: 'Bei allen Tenants, die Alarme haben' });
    // each list is changed by itself unless the person asks for more
    await expect(everywhere).not.toBeChecked();
    await expect(adding).toContainText('Auch bei Tenant South.');
    await everywhere.check();
    await button(adding, 'Hinzufügen').click();
    const added = page.getByRole('alertdialog', { name: 'Was daraus geworden ist' });
    await expect(added.getByRole('region', { name: 'Tenant North' })).toContainText('Hinzugefügt.');
    await expect(added.getByRole('region', { name: 'Tenant South' })).toContainText(
        'Stand schon auf der Liste, als Ben.'
    );
    await button(added, 'Schließen').click();
    await expect(north).toContainText(`Fehlt bei Tenant South: ${ADA.name} (${ADA.number})`);
    await expect(north).not.toContainText('Fehlt hier:');

    // a tenant that refuses does not keep the others from doing it
    await button(north, 'Benjamin entfernen').click();
    const removing = page.getByRole('alertdialog');
    await removing.getByRole('checkbox', { name: 'Bei allen Tenants, die Alarme haben' }).check();
    await button(removing, 'Entfernen').click();
    const removed = page.getByRole('alertdialog', { name: 'Was daraus geworden ist' });
    await expect(removed.getByRole('region', { name: 'Tenant North' })).toContainText('Entfernt.');
    await expect(removed.getByRole('region', { name: 'Tenant South' }).getByRole('alert')).toContainText(
        'The list is full'
    );
    await button(removed, 'Schließen').click();
    await expect(row(north, 'Benjamin')).toBeHidden();
});

test('what a Hammer of a later version answers is shown as it came, and why nobody was told', async ({ page }) => {
    const who = { name: 'Robot', kind: 'machine' };
    const tally = { sms: 'queued', recipients: 4, pending: 1, sent: 1, delivered: 1, failed: 1 };
    const alert = { text: 'Angriff', reason: 'Viele Anmeldungen', by: who, opened_at: new Date().toISOString() };
    const entries = [
        { ...alert, key: 'CASE-1', sms: tally },
        { ...alert, key: 'CASE-2', sms: { ...tally, sms: 'limit' } },
        { ...alert, key: 'CASE-3', sms: { ...tally, sms: 'muted' } },
        { ...alert, key: 'CASE-4' },
    ];
    const list = { entries, total: 4, page: 1, pages: 1, recipients: 4 };
    await page.route('**/api/hammers/north/tools/list_alerts', (route) => route.fulfill({ json: list }));
    await page.reload();
    const north = tenant(page, 'Tenant North');
    for (const shown of ['1 von 4 zugestellt', '1 noch nicht gesendet, 1 unterwegs', '1 fehlgeschlagen']) {
        await expect(row(north, 'CASE-1')).toContainText(shown);
    }
    await expect(row(north, 'CASE-2')).toContainText('Nicht gesendet, zu viele SMS in der letzten Stunde');
    await expect(row(north, 'CASE-3')).toContainText('muted');
    await expect(row(north, 'CASE-4')).toContainText('Nicht mehr aufbewahrt');
    await expect(north).toContainText('4 Personen stehen auf der Liste.');

    // an alert nobody got is not told as one that worked
    const opened = { key: 'CASE-5', outcome: 'opened', sms: 'limit', recipients: 0 };
    await page.route('**/api/hammers/north/tools/alert', (route) => route.fulfill({ json: opened }));
    await button(north, 'Alarm auslösen').click();
    const opening = page.getByRole('alertdialog');
    await opening.getByLabel('Schlüssel').fill('CASE-5');
    const long = `Angriff – ${'x'.repeat(70)}`;
    await opening.getByRole('textbox', { name: 'Text', exact: true }).fill(long);
    await expect(opening).toContainText(
        `${long.length} von 300 Zeichen, gesendet in mindestens 2 Teilen. „–“ liegt außerhalb des SMS-Alphabets.`
    );
    await opening.getByLabel('Grund').fill('Viele Anmeldungen');
    await button(opening, 'Alarmieren').click();
    const answer = page.getByRole('alertdialog', { name: 'Was daraus geworden ist' });
    await expect(answer).toContainText('Der Alarm ist offen.');
    await expect(answer).toContainText(
        'Niemand erfährt es per SMS: Dieser Hammer hat in der letzten Stunde zu viele gesendet.'
    );
    await expect(answer).toContainText('Löse ihn mit demselben Schlüssel noch einmal aus');
});
