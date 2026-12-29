import { Label, makeStyles, Text, tokens } from '@fluentui/react-components';
import { type ReactNode, useId } from 'react';

const useStyles = makeStyles({
    choices: { display: 'flex', flexDirection: 'column', gap: '4px', minWidth: 0 },
    hint: { fontSize: tokens.fontSizeBase200, color: tokens.colorNeutralForeground3 },
});

type Props = { label: string; hint?: string; children: ReactNode };

/**
 * Several checkboxes under one label. A `Field` is for one control: it gives everything inside it the same name, so
 * that a click on one label would tick another box.
 */
export function Choices({ label, hint, children }: Props) {
    const styles = useStyles();
    const id = useId();
    return (
        <div className={styles.choices} role="group" aria-labelledby={id}>
            <Label id={id}>{label}</Label>
            {children}
            {hint !== undefined && <Text className={styles.hint}>{hint}</Text>}
        </div>
    );
}
