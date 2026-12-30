/** Somebody on the list of a Hammer. */
export type Listed = { name: string; number: string };

/** What two lists do not share. */
export type Difference = { missingHere: Listed[]; missingThere: Listed[] };

/**
 * How the list of one Hammer differs from that of another one, told by the numbers: a person may be listed under
 * another name elsewhere. Nothing when both hold the same numbers.
 */
export function differenceOf(here: Listed[], there: Listed[]): Difference | undefined {
    const without = (list: Listed[], other: Listed[]) =>
        list.filter(({ number }) => other.every((one) => one.number !== number));
    const missingHere = without(there, here);
    const missingThere = without(here, there);
    return missingHere.length === 0 && missingThere.length === 0 ? undefined : { missingHere, missingThere };
}
