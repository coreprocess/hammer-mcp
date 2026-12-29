import { makeStyles, tokens } from '@fluentui/react-components';
import { Fragment, type ReactNode } from 'react';

const useStyles = makeStyles({
    list: {
        display: 'grid',
        gridTemplateColumns: 'minmax(120px, max-content) 1fr',
        gap: '12px 24px',
        margin: 0,
        padding: '16px',
        backgroundColor: tokens.colorNeutralBackground1,
        border: `1px solid ${tokens.colorNeutralStroke2}`,
        borderRadius: tokens.borderRadiusLarge,
    },
    name: { color: tokens.colorNeutralForeground2 },
    value: {
        display: 'flex',
        flexDirection: 'column',
        alignItems: 'flex-start',
        gap: '4px',
        margin: 0,
        overflowWrap: 'anywhere',
    },
});

/** A few values, each with its name. */
export function Facts({ facts }: { facts: [name: string, value: ReactNode][] }) {
    const styles = useStyles();
    return (
        <dl className={styles.list}>
            {facts.map(([name, value]) => (
                <Fragment key={name}>
                    <dt className={styles.name}>{name}</dt>
                    <dd className={styles.value}>{value}</dd>
                </Fragment>
            ))}
        </dl>
    );
}
