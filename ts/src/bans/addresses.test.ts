import { expect, test } from 'vitest';
import { addressesIn } from './addresses.ts';

test('addresses are found however they were pasted', () => {
    expect(addressesIn(' 198.51.100.1\r\n198.51.100.2, 203.0.113.3;203.0.113.4\n\n')).toEqual([
        '198.51.100.1',
        '198.51.100.2',
        '203.0.113.3',
        '203.0.113.4',
    ]);
    expect(addressesIn(' \n ')).toEqual([]);
});
