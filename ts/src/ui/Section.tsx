import { makeStyles, Subtitle2 } from '@fluentui/react-components';
import type { ReactNode } from 'react';

const useStyles = makeStyles({
    section: { display: 'flex', flexDirection: 'column', gap: '12px', minWidth: 0 },
    head: {
        display: 'flex',
        flexWrap: 'wrap',
        alignItems: 'center',
        justifyContent: 'space-between',
        gap: '8px 16px',
        minHeight: '32px',
    },
    title: { margin: 0 },
    actions: { display: 'flex', flexWrap: 'wrap', gap: '8px' },
});

type Props = { title: string; actions?: ReactNode; children: ReactNode };

/** A part of a page with its own heading: what one Hammer says. */
export function Section({ title, actions, children }: Props) {
    const styles = useStyles();
    return (
        <section className={styles.section} aria-label={title}>
            <div className={styles.head}>
                <Subtitle2 as="h2" className={styles.title}>
                    {title}
                </Subtitle2>
                {actions !== undefined && <div className={styles.actions}>{actions}</div>}
            </div>
            {children}
        </section>
    );
}
