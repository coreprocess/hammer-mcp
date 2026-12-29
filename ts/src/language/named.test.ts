import { expect, test } from 'vitest';
import { en } from './en.ts';
import { named } from './named.ts';

test('a value is shown in the words of the language, and an unknown one as it came', () => {
    expect(named(en.shutdown.phases, 'stopping')).toBe('Stopping');
    expect(named(en.shutdown.phases, 'paused')).toBe('paused');
    expect(named(en.stop.refusals, 'constructor')).toBe('constructor');
});
