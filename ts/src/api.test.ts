import { afterEach, expect, test, vi } from 'vitest';
import { ApiError, api, type Hammer, isFinalError, isToolMissing } from './api.ts';

const hammer: Hammer = { name: 'one', label: 'One', scope: 'api://one/access' };

function answerWith(status: number, body: unknown) {
    vi.stubGlobal('fetch', async () => Response.json(body, { status }));
}

afterEach(() => {
    vi.unstubAllGlobals();
});

test('an answer is read as what the Hammer says', async () => {
    const who = { name: 'Ada', kind: 'person' };
    const ban = { ip: '198.51.100.7', reason: 'attack', by: who, banned_at: 'now', until: 'later', guarded: false };
    answerWith(200, { entries: [{ ...ban, not_in_list: 'protected', later: 'unknown to this page' }], total: 1 });
    await expect(api.bans(hammer, { search: '', ended: false })).rejects.toThrow(ApiError);

    answerWith(200, { entries: [{ ...ban, not_in_list: 'protected' }], total: 1, page: 1, pages: 1, capacity: 5 });
    const bans = await api.bans(hammer, { search: '', ended: false });
    expect(bans.entries[0]?.not_in_list).toBe('protected');
    expect(bans.capacity).toBe(5);
});

test('what a Hammer of a later version names is read as what it says', async () => {
    const who = { name: 'Robot', kind: 'machine' };
    const order = { by: who, reason: 'attack', at: 'now' };
    // a stop that was carried out must not look like a failure because of a word this page does not know
    const accepted = { id: '/a', name: 'a', kind: 'database', subscription: 'shop', again: false };
    const refused = { target: '/b', code: 'over_budget', message: 'Too dear.' };
    answerWith(200, { accepted: [accepted], already: [], unseen: ['/c'], refused: [refused], skipped: [] });
    const stopped = await api.stop(hammer, { resources: ['/a', '/b', '/c'], reason: 'attack' });
    expect(stopped.accepted[0]?.kind).toBe('database');
    expect(stopped.refused[0]?.code).toBe('over_budget');
    expect(stopped.unseen).toEqual(['/c']);

    const entry = { ...accepted, subscription_id: '1', stop: order, stop_again: order };
    const paging = { total: 1, page: 1, pages: 1 };
    answerWith(200, { entries: [{ ...entry, phase: 'paused', azure: 'frozen' }], ...paging });
    const now = await api.stopped(hammer, false, {});
    expect(now.entries[0]).toMatchObject({ phase: 'paused', azure: 'frozen', stop_again: { by: who } });
    answerWith(200, { entries: [{ ...entry, ended_at: 'then', outcome: 'replaced' }], ...paging });
    expect((await api.stopped(hammer, true, {})).entries[0]?.outcome).toBe('replaced');

    const group = { id: '1', name: 'shop', counts: { database: 2, job: 1 }, skipped: 0 };
    answerWith(200, { subscriptions: [group], skipped: [] });
    expect((await api.targets(hammer)).subscriptions[0]?.counts).toEqual({ database: 2, job: 1 });

    const ban = { ip: '198.51.100.7', reason: 'attack', by: who, banned_at: 'now', until: 'later', guarded: false };
    const past = { ...ban, not_in_list: 'quarantined', ended_at: 'then', end: 'replaced' };
    answerWith(200, { entries: [past], ...paging, capacity: 5 });
    const bans = await api.bans(hammer, { search: '', ended: true });
    expect(bans.entries[0]).toMatchObject({ end: 'replaced', not_in_list: 'quarantined', by: who });
    answerWith(200, { banned: [], kept: [], refused: [{ ip: '198.51.100.8', code: 'quarantined' }] });
    const banned = await api.ban(hammer, { ips: ['198.51.100.8'], hours: 1, reason: 'attack' });
    expect(banned.refused[0]?.code).toBe('quarantined');
});

test('what is no answer of a Hammer is an error, not a page of nothing', async () => {
    for (const body of [{}, [], 'text', { entries: 'none' }, { entries: [{ ip: 1 }], total: 1, page: 1, pages: 1 }]) {
        answerWith(200, body);
        const failed = await api.bans(hammer, { search: '', ended: false }).catch((error: unknown) => error);
        expect(failed).toBeInstanceOf(ApiError);
        expect(failed).toMatchObject({ status: 502 });
    }
});

test('a refusal comes with the words of the Hammer', async () => {
    answerWith(403, { error: { message: 'Your sign-in lacks the role Hammer.Ban.' } });
    const refused = api.ban(hammer, { ips: ['198.51.100.7'], hours: 1, reason: 'attack' });
    await expect(refused).rejects.toMatchObject({ status: 403, message: 'Your sign-in lacks the role Hammer.Ban.' });

    answerWith(502, { error: { message: 7 } });
    await expect(api.targets(hammer)).rejects.toMatchObject({ message: 'The server answered with 502.' });
});

test('what a Hammer says about its alerts and its list is read, also from one of a later version', async () => {
    const who = { name: 'Ada', kind: 'person' };
    const tally = { sms: 'queued', recipients: 2, pending: 0, sent: 1, delivered: 1, failed: 0 };
    const alert = { key: 'CASE-1', text: 'Attack on the shop', reason: 'attack', by: who, opened_at: 'now' };
    const paging = { total: 1, page: 1, pages: 1 };
    answerWith(200, { entries: [{ ...alert, sms: tally }], ...paging, recipients: 2 });
    const open = await api.alerts(hammer, false, {});
    expect(open.recipients).toBe(2);
    expect(open.entries[0]?.sms).toEqual(tally);
    // the messages of an old alert are not kept, and why nothing was sent may be a word this page does not know
    const end = { ended_at: 'then', ended_by: who, end_reason: 'over', end_sms: { ...tally, sms: 'muted' } };
    answerWith(200, { entries: [{ ...alert, ...end }], ...paging, recipients: 0 });
    const ended = await api.alerts(hammer, true, {});
    expect(ended.entries[0]).toMatchObject({ ended_by: who, end_sms: { sms: 'muted' } });
    expect(ended.entries[0]?.sms).toBeUndefined();

    answerWith(200, { key: 'CASE-1', outcome: 'opened', sms: 'limit', recipients: 0 });
    const opened = await api.alert(hammer, { key: 'CASE-1', text: 'Attack on the shop', reason: 'attack' });
    expect(opened).toEqual({ key: 'CASE-1', outcome: 'opened', sms: 'limit', recipients: 0 });
    // a call that changed nothing tells nobody
    answerWith(200, { key: 'CASE-1', outcome: 'not_open' });
    expect(await api.endAlert(hammer, 'CASE-1', 'over')).toEqual({ key: 'CASE-1', outcome: 'not_open' });

    const last = { kind: 'drill', at: 'now', stage: 'failed', why: 'blocked', code: 30003 };
    const recipient = { id: 1, name: 'Ada', number: '+447700900101', added_by: who, added_at: 'now' };
    answerWith(200, { recipients: [recipient, { ...recipient, id: 2, last }], capacity: 20 });
    const list = await api.recipients(hammer);
    expect(list.capacity).toBe(20);
    expect(list.recipients[0]?.last).toBeUndefined();
    expect(list.recipients[1]?.last).toEqual(last);
    answerWith(200, { outcome: 'already', id: 1, name: 'Ada' });
    expect((await api.addRecipient(hammer, 'A. Lovelace', '+44 7700 900101')).name).toBe('Ada');
});

test('a stop and a start say whether people are told by SMS, where a Hammer does that', async () => {
    const stopped = { accepted: [], already: [], unseen: [], refused: [], skipped: [] };
    answerWith(200, stopped);
    expect((await api.stop(hammer, { resources: ['/a'], reason: 'attack' })).sms).toBeUndefined();
    answerWith(200, { ...stopped, sms: 'no_recipients' });
    expect((await api.stop(hammer, { resources: ['/a'], reason: 'attack' })).sms).toBe('no_recipients');
    answerWith(200, { accepted: ['/a'], already: [], cancelled: [], not_stopped: [], sms: 'queued' });
    expect((await api.start(hammer, { all: true, reason: 'over' })).sms).toBe('queued');
});

test('a Hammer that does not have a tool is told apart from one that fails', async () => {
    answerWith(501, { error: { message: 'This Hammer does not have this tool.' } });
    const missing: unknown = await api.alerts(hammer, false, {}).catch((error: unknown) => error);
    expect(isToolMissing(missing)).toBe(true);
    // it will not have the tool a moment later
    expect(isFinalError(missing)).toBe(true);

    answerWith(502, { error: { message: 'This Hammer cannot be reached at the moment.' } });
    const unreachable: unknown = await api.alerts(hammer, false, {}).catch((error: unknown) => error);
    expect(isToolMissing(unreachable)).toBe(false);
    expect(isFinalError(unreachable)).toBe(false);
});
