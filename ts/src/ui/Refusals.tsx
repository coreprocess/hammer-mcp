import { makeStyles } from '@fluentui/react-components';

const useStyles = makeStyles({
    list: { margin: 0, paddingLeft: '20px', maxHeight: '240px', overflowY: 'auto', overflowWrap: 'anywhere' },
});

/** What was refused or left out, each with the reason if it has one of its own. */
export function Refusals({ items }: { items: { what: string; why?: string }[] }) {
    const styles = useStyles();
    return (
        <ul className={styles.list}>
            {items.map(({ what, why }, index) => (
                <li key={index}>
                    <strong>{what}</strong>
                    {why !== undefined && `: ${why}`}
                </li>
            ))}
        </ul>
    );
}
