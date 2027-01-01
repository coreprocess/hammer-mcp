// How long an SMS gets. A text of the SMS alphabet fits into one message with up to 160 characters; one character
// outside it makes the whole text take twice the room and more.

/** The alphabet of an SMS (GSM 03.38): each of these takes seven bits. */
const PLAIN =
    '@£$¥èéùìòÇ\nØø\rÅåΔ_ΦΓΛΩΠΨΣΘΞÆæßÉ !"#¤%&\'()*+,-./0123456789:;<=>?' +
    '¡ABCDEFGHIJKLMNOPQRSTUVWXYZÄÖÑÜ§¿abcdefghijklmnopqrstuvwxyzäöñüà';
/** These belong to it, too, and take the room of two. */
const DOUBLE = '^{}\\[~]|€';

const ONE_PLAIN = 160;
const PART_PLAIN = 153;
const ONE_FOREIGN = 70;
const PART_FOREIGN = 67;

/** `foreign` is the first character outside the SMS alphabet, if there is one. */
export type SmsLength = { parts: number; foreign?: string };

const partsOf = (units: number, one: number, part: number) => (units <= one ? 1 : Math.ceil(units / part));

/** In how many parts a text is sent as an SMS. */
export function smsLengthOf(text: string): SmsLength {
    const characters = [...text];
    const foreign = characters.find((character) => !PLAIN.includes(character) && !DOUBLE.includes(character));
    if (foreign !== undefined) {
        // such a text is sent with sixteen bits a character, and some characters take two of those
        return { parts: partsOf(text.length, ONE_FOREIGN, PART_FOREIGN), foreign };
    }
    const units = characters.reduce((sum, character) => sum + (DOUBLE.includes(character) ? 2 : 1), 0);
    return { parts: partsOf(units, ONE_PLAIN, PART_PLAIN) };
}
