import { expect, test } from 'vitest';
import type { Banned, Hammer } from '../api.ts';
import { askEach } from '../askEach.ts';
import { bannedIn, guardedIn, isComplete } from './outcomes.ts';

const one: Hammer = { name: 'one', label: 'One', scope: 'api://one/access' };
const two: Hammer = { name: 'two', label: 'Two', scope: 'api://two/access' };
const banned = (change: Partial<Banned> = {}): Banned => ({
    banned: ['198.51.100.1'],
    kept: [],
    refused: [],
    ...change,
});

test('a Hammer that fails does not keep the others from banning', async () => {
    const outcomes = await askEach([one, two], async (hammer) => {
        if (hammer === two) {
            throw new Error('unreachable');
        }
        return banned();
    });
    expect(outcomes.map(({ hammer }) => hammer.name)).toEqual(['one', 'two']);
    expect(outcomes[0]?.answer?.banned).toEqual(['198.51.100.1']);
    expect(outcomes[1]?.error).toBeInstanceOf(Error);
    expect(bannedIn(outcomes)).toBe(1);
    expect(isComplete(outcomes)).toBe(false);
});

test('only what was banned everywhere needs no word', () => {
    expect(isComplete([{ hammer: one, answer: banned() }])).toBe(true);
    const kept = banned({ banned: [], kept: [{ ip: '198.51.100.1', until: '2026-01-01T00:00:00Z' }] });
    expect(isComplete([{ hammer: one, answer: kept }])).toBe(false);
});

test('guarded addresses are found for each Hammer', () => {
    const refused = banned({
        refused: [
            { ip: '198.51.100.2', code: 'guarded' },
            { ip: '198.51.100.3', code: 'protected' },
        ],
    });
    const outcomes = [
        { hammer: one, answer: refused },
        { hammer: two, answer: banned() },
    ];
    expect(guardedIn(outcomes)).toEqual([{ hammer: one, ips: ['198.51.100.2'] }]);
});
