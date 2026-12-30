import { Field, Input, Text } from '@fluentui/react-components';
import { useState } from 'react';
import { type Added, api, type Hammer } from '../api.ts';
import { type Asked, askEach } from '../askEach.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { named } from '../language/named.ts';
import { FormDialog } from '../ui/FormDialog.tsx';
import { useNotify } from '../ui/notify.tsx';
import { Everywhere, EverywhereAnswer } from './Everywhere.tsx';

const MAX_NAME = 60;
/** `+` and 8 to 15 digits; the Hammer takes the spaces out. */
const NUMBER = ' *\\+( *[0-9]){8,15} *';

/** `others` are the tenants whose list can be changed in the same way. */
type Props = { hammer: Hammer; others: Hammer[]; onClose: () => void };

/** Puts somebody on the list of one tenant, or on those of all. */
export function AddRecipientDialog({ hammer, others, onClose }: Props) {
    const { texts } = useWords();
    const notify = useNotify();
    const [name, setName] = useState('');
    const [number, setNumber] = useState('');
    const [isEverywhere, setIsEverywhere] = useState(false);
    const [outcomes, setOutcomes] = useState<Asked<Added>[]>();
    const words = texts.addRecipient;
    const say = (added: Added) =>
        added.outcome === 'already' ? words.already(added.name) : named(words.outcomes, added.outcome);

    if (outcomes !== undefined) {
        return <EverywhereAnswer outcomes={outcomes} say={say} onClose={onClose} />;
    }
    const add = (where: Hammer) => api.addRecipient(where, name, number);
    // at this tenant alone a refusal is an error of the dialog; at several, each one says what it made of it
    const submit = async (): Promise<Added | Asked<Added>[]> =>
        isEverywhere ? askEach([hammer, ...others], add) : add(hammer);
    return (
        <FormDialog
            title={words.title(hammer.label)}
            submitLabel={words.submit}
            submit={submit}
            onDone={(result) => {
                if (Array.isArray(result)) {
                    setOutcomes(result);
                    return;
                }
                notify(result.outcome === 'added' ? words.done(result.name) : say(result));
                onClose();
            }}
            onClose={onClose}
        >
            <Text>{words.text}</Text>
            <Field label={words.name} required>
                <Input
                    value={name}
                    onChange={(_, { value }) => setName(value)}
                    maxLength={MAX_NAME}
                    required
                    autoFocus
                />
            </Field>
            <Field label={words.number} hint={words.numberHint} required>
                <Input
                    type="tel"
                    value={number}
                    onChange={(_, { value }) => setNumber(value)}
                    pattern={NUMBER}
                    title={words.numberHint}
                    required
                />
            </Field>
            <Everywhere others={others} isChosen={isEverywhere} onChoose={setIsEverywhere} />
        </FormDialog>
    );
}
