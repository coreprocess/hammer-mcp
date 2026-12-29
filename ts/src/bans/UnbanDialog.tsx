import { Field, Input, Text } from '@fluentui/react-components';
import { useState } from 'react';
import { api, type Hammer } from '../api.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { FormDialog } from '../ui/FormDialog.tsx';
import { useNotify } from '../ui/notify.tsx';

const MAX_REASON = 200;

type Props = { hammer: Hammer; ip: string; onClose: () => void };

/** Takes the ban of one address back at one tenant. */
export function UnbanDialog({ hammer, ip, onClose }: Props) {
    const { texts } = useWords();
    const notify = useNotify();
    const [reason, setReason] = useState('');
    const words = texts.unban;
    return (
        <FormDialog
            title={words.title(ip)}
            submitLabel={texts.bans.unban}
            submit={() => api.unban(hammer, [ip], reason)}
            onDone={() => {
                notify(words.done(ip));
                onClose();
            }}
            onClose={onClose}
        >
            <Text>{words.text(hammer.label)}</Text>
            <Field label={texts.common.reason} hint={texts.common.reasonHint} required>
                <Input
                    value={reason}
                    onChange={(_, { value }) => setReason(value)}
                    maxLength={MAX_REASON}
                    required
                    autoFocus
                />
            </Field>
        </FormDialog>
    );
}
