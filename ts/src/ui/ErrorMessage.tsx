import {
    Button,
    MessageBar,
    MessageBarActions,
    MessageBarBody,
    MessageBarTitle,
    makeStyles,
} from '@fluentui/react-components';
import { type ReactNode, useContext } from 'react';
import { ApiError, isSignInEnded, SignInEndedError, UnreachableError } from '../api.ts';
import type { Texts } from '../language/en.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { SignInContext } from '../signin/SignInContext.ts';

const useStyles = makeStyles({
    body: { whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' },
});

/** What went wrong in the person's language, and what the Hammer says about it in English. */
function describe(error: unknown, { errors }: Texts): { text: string; detail?: string } {
    if (isSignInEnded(error)) {
        return { text: errors.signInEnded };
    }
    if (error instanceof UnreachableError) {
        return { text: errors.unreachable };
    }
    if (error instanceof ApiError) {
        // a gateway in between says nothing more than that
        const detail = error.status === 502 ? undefined : error.message;
        return { text: errors[error.status] ?? errors.unknown, detail };
    }
    return { text: errors.unknown, detail: error instanceof Error ? error.message : String(error) };
}

type Props = { error: unknown; title?: string; actions?: ReactNode };

/** What went wrong. Shows nothing while there is no error. */
export function ErrorMessage({ error, title, actions }: Props) {
    const styles = useStyles();
    const { texts } = useWords();
    const signIn = useContext(SignInContext)?.signIn;
    if (error === null || error === undefined) {
        return null;
    }
    const { text, detail } = describe(error, texts);
    // leaving the page at once would lose what the person is doing, so they decide when to sign in again
    const scope = error instanceof SignInEndedError ? error.scope : undefined;
    const signInAgain = isSignInEnded(error) && !signIn?.isOpen ? () => signIn?.signIn(scope) : undefined;
    return (
        <MessageBar intent="error" layout="multiline" role="alert">
            <MessageBarBody className={styles.body}>
                {title !== undefined && <MessageBarTitle>{title}</MessageBarTitle>} {text}{' '}
                {detail !== undefined && <span lang="en">{detail}</span>}
            </MessageBarBody>
            {(actions !== undefined || signInAgain !== undefined) && (
                <MessageBarActions>
                    {signInAgain && <Button onClick={() => signInAgain()}>{texts.errors.signInAgain}</Button>}
                    {actions}
                </MessageBarActions>
            )}
        </MessageBar>
    );
}
