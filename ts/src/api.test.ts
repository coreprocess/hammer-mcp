import { afterEach, expect, test, vi } from 'vitest';
import { ApiError, api, type Hammer } from './api.ts';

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
