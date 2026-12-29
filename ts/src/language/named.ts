/**
 * The words for a value a Hammer answered, such as a kind, a phase or the reason of a refusal. A Hammer of a later
 * version may answer one this page has no words for: that is shown as it came, and it is no error.
 */
export function named(names: Readonly<Record<string, string>>, value: string): string {
    // not `names[value]` alone: every object answers to `constructor`
    const known = Object.hasOwn(names, value) ? names[value] : undefined;
    return known ?? value;
}
