// Signing in with Microsoft Entra ID: authorization code flow with PKCE in the whole window, tokens in
// `sessionStorage`. The person signs in once; the token for each Hammer comes from that sign-in.

import {
    AuthError,
    BrowserCacheLocation,
    CacheLookupPolicy,
    InteractionRequiredAuthError,
    PublicClientApplication,
} from '@azure/msal-browser';
import { type SignInConfig, SignInEndedError } from '../api.ts';
import type { SignIn } from './signIn.ts';

/** Nobody when the browser is on its way to the sign-in page. `scopes` has one scope for each Hammer. */
export async function startEntraSignIn(config: SignInConfig, scopes: string[]): Promise<SignIn | undefined> {
    const msal = new PublicClientApplication({
        auth: {
            clientId: config.client_id,
            authority: `${config.authority}/${config.tenant_id}`,
            // exactly as registered, with the slash
            redirectUri: `${window.location.origin}/`,
            postLogoutRedirectUri: `${window.location.origin}/`,
        },
        cache: { cacheLocation: BrowserCacheLocation.SessionStorage },
    });
    // One request can ask for one Hammer only; the person agrees to the others in the same step.
    const request = (wanted = scopes[0]) => ({
        scopes: wanted === undefined ? [] : [wanted],
        extraScopesToConsent: scopes.filter((scope) => scope !== wanted),
    });
    await msal.initialize();
    const returned = await msal.handleRedirectPromise();
    const account = returned?.account ?? msal.getActiveAccount() ?? msal.getAllAccounts()[0];
    if (account === undefined) {
        await msal.loginRedirect(request());
        return undefined;
    }
    msal.setActiveAccount(account);

    const accessToken = async (scope: string) => {
        try {
            const result = await msal.acquireTokenSilent({
                scopes: [scope],
                account,
                // no hidden frame: when the refresh token has ended, the person signs in again
                cacheLookupPolicy: CacheLookupPolicy.AccessTokenAndRefreshToken,
            });
            return result.accessToken;
        } catch (error) {
            throw isEnded(error) ? new SignInEndedError(scope) : error;
        }
    };
    return {
        name: account.name ?? account.username,
        accessToken,
        signIn: (scope) => msal.acquireTokenRedirect({ ...request(scope), account }),
        switchAccount: () => msal.loginRedirect({ ...request(), prompt: 'select_account' }),
        signOut: () => msal.logoutRedirect({ account }),
    };
}

/** A refresh token of a web app ends after a day; Entra ID then answers with `invalid_grant`. */
function isEnded(error: unknown) {
    const isRefused = error instanceof AuthError && error.errorCode === 'invalid_grant';
    return isRefused || error instanceof InteractionRequiredAuthError;
}
