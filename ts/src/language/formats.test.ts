import { expect, test } from 'vitest';
import { capitalised, createFormats, daysUntil } from './formats.ts';

const de = createFormats('de-DE');
const en = createFormats('en-GB');
const now = new Date(2026, 11, 24, 10).getTime();
const at = (...parts: [number, number, number, number, number]) => new Date(...parts).toISOString();

test('moments are named by the day', () => {
    expect(de.moment(at(2026, 11, 24, 9, 12), now)).toBe('heute, 09:12');
    expect(capitalised(en.moment(at(2026, 11, 23, 16, 40), now))).toBe('Yesterday, 16:40');
    expect(de.moment(at(2026, 11, 21, 7, 0), now)).toBe('21. Dezember, 07:00');
    expect(en.moment(at(2025, 11, 21, 7, 0), now)).toBe('21 December 2025, 07:00');
    expect(de.moment(at(2026, 11, 25, 9, 12), now)).toBe('morgen, 09:12');
});

test('days are counted by midnights', () => {
    expect(daysUntil(at(2026, 11, 24, 23, 59), now)).toBe(0);
    expect(daysUntil(at(2026, 11, 25, 0, 1), now)).toBe(1);
    expect(daysUntil(at(2026, 11, 31, 1, 0), now)).toBe(7);
});

test('a term is as short as it can be said', () => {
    expect(de.duration(24 * 60 * 60)).toBe('24 Stunden');
    expect(en.duration(7 * 24 * 60 * 60)).toBe('7 days');
    expect(de.duration(90 * 60)).toBe('90 Minuten');
});
