import { expect, test } from 'vitest';
import { smsLengthOf } from './sms.ts';

test('a text of the SMS alphabet fits into one message with up to 160 characters', () => {
    expect(smsLengthOf('')).toEqual({ parts: 1 });
    expect(smsLengthOf('Angriff auf den Shop: Bitte prüfen, ob wir alles stoppen müssen.')).toEqual({ parts: 1 });
    expect(smsLengthOf('x'.repeat(160))).toEqual({ parts: 1 });
    // each part of a longer text says where it belongs, which takes room
    expect(smsLengthOf('x'.repeat(161))).toEqual({ parts: 2 });
    expect(smsLengthOf('x'.repeat(306))).toEqual({ parts: 2 });
    expect(smsLengthOf('x'.repeat(307))).toEqual({ parts: 3 });
});

test('some characters of the SMS alphabet take the room of two', () => {
    expect(smsLengthOf(`${'x'.repeat(158)}€`)).toEqual({ parts: 1 });
    expect(smsLengthOf(`${'x'.repeat(159)}€`)).toEqual({ parts: 2 });
    expect(smsLengthOf('[]'.repeat(40))).toEqual({ parts: 1 });
    expect(smsLengthOf('[]'.repeat(41))).toEqual({ parts: 2 });
});

test('one character outside the SMS alphabet makes the parts shorter, and it is named', () => {
    expect(smsLengthOf('Angriff – bitte prüfen')).toEqual({ parts: 1, foreign: '–' });
    expect(smsLengthOf(`${'x'.repeat(69)}„`)).toEqual({ parts: 1, foreign: '„' });
    expect(smsLengthOf(`${'x'.repeat(70)}„`)).toEqual({ parts: 2, foreign: '„' });
    expect(smsLengthOf(`${'x'.repeat(134)}ç`)).toEqual({ parts: 3, foreign: 'ç' });
    // an emoji takes the room of two
    expect(smsLengthOf(`${'x'.repeat(69)}🔥`)).toEqual({ parts: 2, foreign: '🔥' });
});
