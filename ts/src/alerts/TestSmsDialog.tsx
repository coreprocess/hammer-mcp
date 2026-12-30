import { Text } from '@fluentui/react-components';
import { useState } from 'react';
import { api, type Hammer } from '../api.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { named } from '../language/named.ts';
import { FormDialog } from '../ui/FormDialog.tsx';
import { useNotify } from '../ui/notify.tsx';
import type { Listed } from './compare.ts';

type Props = { hammer: Hammer; recipient: Listed; onClose: () => void };

/** Sends one SMS to one number of the list, to see that it arrives. */
export function TestSmsDialog({ hammer, recipient, onClose }: Props) {
    const { texts } = useWords();
    const notify = useNotify();
    const [outcome, setOutcome] = useState<string>();
    const words = texts.testSms;
    const { name, number } = recipient;

    if (outcome !== undefined) {
        return (
            <FormDialog key="answer" title={words.result} submit={async () => undefined} onClose={onClose}>
                <Text>{named(words.outcomes, outcome)}</Text>
            </FormDialog>
        );
    }
    return (
        <FormDialog
            key="question"
            title={words.title(name)}
            submitLabel={words.submit}
            submit={() => api.testRecipient(hammer, number)}
            onDone={(tested) => {
                if (tested.outcome !== 'queued') {
                    setOutcome(tested.outcome);
                    return;
                }
                notify(words.done(name));
                onClose();
            }}
            onClose={onClose}
        >
            <Text>{words.text(number, hammer.label)}</Text>
        </FormDialog>
    );
}
