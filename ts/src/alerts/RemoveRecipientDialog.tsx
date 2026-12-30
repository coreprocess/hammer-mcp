import { Text } from '@fluentui/react-components';
import { useState } from 'react';
import { api, type Hammer, type Removed } from '../api.ts';
import { type Asked, askEach } from '../askEach.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { named } from '../language/named.ts';
import { FormDialog } from '../ui/FormDialog.tsx';
import { useNotify } from '../ui/notify.tsx';
import type { Listed } from './compare.ts';
import { Everywhere, EverywhereAnswer } from './Everywhere.tsx';

/** `others` are the tenants whose list can be changed in the same way. */
type Props = { hammer: Hammer; others: Hammer[]; recipient: Listed; onClose: () => void };

/** Takes somebody off the list of one tenant, or off those of all. */
export function RemoveRecipientDialog({ hammer, others, recipient, onClose }: Props) {
    const { texts } = useWords();
    const notify = useNotify();
    const [isEverywhere, setIsEverywhere] = useState(false);
    const [outcomes, setOutcomes] = useState<Asked<Removed>[]>();
    const words = texts.removeRecipient;
    const { name, number } = recipient;
    const say = (removed: Removed) => named(words.outcomes, removed.outcome);

    if (outcomes !== undefined) {
        return <EverywhereAnswer outcomes={outcomes} say={say} onClose={onClose} />;
    }
    const remove = (where: Hammer) => api.removeRecipient(where, number);
    // at this tenant alone a refusal is an error of the dialog; at several, each one says what it made of it
    const submit = async (): Promise<Removed | Asked<Removed>[]> =>
        isEverywhere ? askEach([hammer, ...others], remove) : remove(hammer);
    return (
        <FormDialog
            title={words.title(name)}
            submitLabel={texts.recipients.remove}
            isDanger
            submit={submit}
            onDone={(result) => {
                if (Array.isArray(result)) {
                    setOutcomes(result);
                    return;
                }
                notify(result.outcome === 'removed' ? words.done(name) : say(result));
                onClose();
            }}
            onClose={onClose}
        >
            <Text>{words.text(number, hammer.label)}</Text>
            <Everywhere others={others} isChosen={isEverywhere} onChoose={setIsEverywhere} />
        </FormDialog>
    );
}
