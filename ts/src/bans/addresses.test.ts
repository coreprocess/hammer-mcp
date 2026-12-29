import { expect, test } from 'vitest';
import { addressesIn } from './addresses.ts';

test('addresses are found however they were pasted', () => {
    expect(addressesIn(' 198.51.100.1\r\n198.51.100.2, 203.0.113.3;203.0.113.4\n\n')).toEqual([
        '198.51.100.1',
        '198.51.100.2',
        '203.0.113.3',
        '203.0.113.4',
    ]);
    expect(addressesIn('2001:db8:1:2::7, 2001:DB8:1:3::/64;198.51.100.1\n')).toEqual([
        '2001:db8:1:2::7',
        '2001:DB8:1:3::/64',
        '198.51.100.1',
    ]);
    expect(addressesIn(' \n ')).toEqual([]);
});
