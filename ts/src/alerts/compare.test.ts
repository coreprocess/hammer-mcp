import { expect, test } from 'vitest';
import { differenceOf } from './compare.ts';

const ada = { name: 'Ada', number: '+447700900101' };
const ben = { name: 'Ben', number: '+447700900102' };
const cleo = { name: 'Cleo', number: '+447700900103' };

test('lists with the same numbers do not differ, whatever the names and the order', () => {
    expect(differenceOf([], [])).toBeUndefined();
    expect(differenceOf([ada, ben], [{ ...ben, name: 'Benjamin' }, ada])).toBeUndefined();
});

test('what is missing is named for each side', () => {
    expect(differenceOf([ada, ben], [ben, cleo])).toEqual({ missingHere: [cleo], missingThere: [ada] });
    expect(differenceOf([], [ada])).toEqual({ missingHere: [ada], missingThere: [] });
    expect(differenceOf([ada], [])).toEqual({ missingHere: [], missingThere: [ada] });
});
