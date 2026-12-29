// Who uses the console: somebody who signed in with Microsoft Entra ID, or, on a server for development, everybody.

import type { Hammer, SignInConfig } from '../api.ts';

export type SignIn = {
    /** A server for development: there is nobody to sign out. */
    isOpen?: boolean;
    /** What the person is called. */
    name: string;
    /** The token of the person for one Hammer. */
    accessToken: (scope: string) => Promise<string | undefined>;
    /** Goes to the sign-in page and comes back to this address; with a scope, to get what the sign-in lacks. */
    signIn: (scope?: string) => Promise<void>;
    /** The same, with a choice of accounts. */
    switchAccount: () => Promise<void>;
    signOut: () => Promise<void>;
};

const nothing = async () => undefined;
const open: SignIn = {
    isOpen: true,
    name: 'Developer',
    accessToken: nothing,
    signIn: nothing,
    switchAccount: nothing,
    signOut: nothing,
};

/** The sign-in of this installation; nobody when the browser is on its way to the sign-in page. */
export async function startSignIn(config: SignInConfig | null, hammers: Hammer[]): Promise<SignIn | undefined> {
    if (config === null) {
        return open;
    }
    const { startEntraSignIn } = await import('./entra.ts');
    return startEntraSignIn(config, scopesOf(hammers));
}

/** What a sign-in asks for: each Hammer has its own scope, and a token is good for one of them only. */
export function scopesOf(hammers: Hammer[]): string[] {
    return [...new Set(hammers.map(({ scope }) => scope))];
}
