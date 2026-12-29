import { Button, makeStyles, Spinner, tokens } from '@fluentui/react-components';
import { type ReactNode, useEffect, useState } from 'react';
import { api, type Hammer, setTokenSource } from '../api.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { ErrorMessage } from '../ui/ErrorMessage.tsx';
import { SignInContext } from './SignInContext.ts';
import { type SignIn, startSignIn } from './signIn.ts';

const useStyles = makeStyles({
    page: {
        minHeight: '100vh',
        boxSizing: 'border-box',
        padding: '24px',
        display: 'grid',
        placeContent: 'center',
        justifyItems: 'center',
        gap: '16px',
        backgroundColor: tokens.colorNeutralBackground2,
    },
    actions: { display: 'flex', flexWrap: 'wrap', gap: '8px' },
});

/** Empty until something is known, and while the browser is on its way to the sign-in page. */
type State = { signIn?: SignIn; hammers?: Hammer[]; error?: unknown };

/**
 * Finds out who is in front of the screen before anything else is loaded. What the person may do is up to each
 * Hammer: the console itself asks nobody and decides nothing.
 */
async function enter(): Promise<State> {
    try {
        const { sign_in, hammers } = await api.config();
        const signIn = await startSignIn(sign_in, hammers);
        if (signIn === undefined) {
            return {};
        }
        setTokenSource(signIn.accessToken);
        return { signIn, hammers };
    } catch (error) {
        return { error };
    }
}

// once per page, not per mount: the answer in the address can be redeemed only once
const entered = enter();

export function SignInGate({ children }: { children: ReactNode }) {
    const styles = useStyles();
    const { texts } = useWords();
    const [{ signIn, hammers, error }, setState] = useState<State>({});

    useEffect(() => {
        entered.then(setState);
    }, []);

    if (signIn !== undefined && hammers !== undefined) {
        return <SignInContext value={{ signIn, hammers }}>{children}</SignInContext>;
    }
    return (
        <main className={styles.page}>
            {error === undefined && <Spinner label={texts.signIn.running} />}
            <ErrorMessage error={error} title={texts.signIn.failed} />
            {error !== undefined && (
                <div className={styles.actions}>
                    <Button onClick={() => window.location.reload()}>{texts.common.tryAgain}</Button>
                </div>
            )}
        </main>
    );
}
