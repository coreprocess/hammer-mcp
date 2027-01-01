import { makeStyles, tokens } from '@fluentui/react-components';
import type { Tally } from '../api.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { named } from '../language/named.ts';
import { useLayoutStyles } from '../ui/useLayoutStyles.ts';

const useStyles = makeStyles({
    delivery: {
        display: 'inline-flex',
        flexDirection: 'column',
        alignItems: 'flex-start',
        gap: '2px',
        verticalAlign: 'top',
    },
    failed: { color: tokens.colorStatusDangerForeground1 },
});

/** How far the SMS of one occasion got. `about` says which occasion, where a row has two. */
export function Delivery({ tally, about }: { tally: Tally | undefined; about?: string }) {
    const styles = useStyles();
    const layout = useLayoutStyles();
    const { texts, formats } = useWords();
    const words = texts.sms;
    const said = (text: string) => (about === undefined ? text : `${about}: ${text}`);
    if (tally === undefined) {
        return <span>{said(words.forgotten)}</span>;
    }
    const { sms, recipients, pending, sent, delivered, failed } = tally;
    if (sms !== 'queued') {
        return <span>{said(named(words.notSent, sms))}</span>;
    }
    const count = formats.number;
    const underWay = [
        ...(pending > 0 ? [words.pending(count(pending))] : []),
        ...(sent > 0 ? [words.sent(count(sent))] : []),
    ];
    return (
        <span className={styles.delivery}>
            <span>{said(words.delivered(count(delivered), count(recipients)))}</span>
            {underWay.length > 0 && <span className={layout.small}>{underWay.join(', ')}</span>}
            {failed > 0 && <span className={styles.failed}>{words.failed(count(failed))}</span>}
        </span>
    );
}
