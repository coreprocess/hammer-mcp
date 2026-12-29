/** What a person typed or pasted, one address after the other. The server checks each of them. */
export function addressesIn(text: string): string[] {
    return text.split(/[\s,;]+/).filter((part) => part !== '');
}
