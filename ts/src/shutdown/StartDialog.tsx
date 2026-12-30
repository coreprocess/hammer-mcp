import { Field, Input, Text } from '@fluentui/react-components';
import { useState } from 'react';
import { api, type Hammer } from '../api.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { named } from '../language/named.ts';
import { FormDialog } from '../ui/FormDialog.tsx';
import { useNotify } from '../ui/notify.tsx';

const MAX_REASON = 200;

/** One resource, or everything Hammer stopped at the tenant. */
export type Which = 'all' | { id: string; name: string };

type Props = { hammer: Hammer; which: Which; onClose: () => void };

export function StartDialog({ hammer, which, onClose }: Props) {
    const { texts, formats } = useWords();
    const notify = useNotify();
    const [reason, setReason] = useState('');
    const words = texts.start;
    const wish = which === 'all' ? { all: true, reason } : { resources: [which.id], reason };
    return (
        <FormDialog
            title={which === 'all' ? words.titleAll(hammer.label) : words.title(which.name)}
            submitLabel={words.submit}
            submit={() => api.start(hammer, wish)}
            onDone={({ accepted, cancelled, sms }) => {
                const count = accepted.length + cancelled.length;
                const done = count === 0 ? words.nothing : words.done(formats.number(count), count === 1);
                // a Hammer that tells people by SMS says whether it does so for this start
                notify(sms === undefined ? done : texts.sms.after(done, named(texts.sms.told, sms)));
                onClose();
            }}
            onClose={onClose}
        >
            <Text>{words.text}</Text>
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
