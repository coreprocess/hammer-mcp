import { Checkbox, Field, Text } from '@fluentui/react-components';
import type { Hammer } from '../api.ts';
import type { Asked } from '../askEach.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { ErrorMessage } from '../ui/ErrorMessage.tsx';
import { FormDialog } from '../ui/FormDialog.tsx';
import { Section } from '../ui/Section.tsx';

type Props = { others: Hammer[]; isChosen: boolean; onChoose: (isChosen: boolean) => void };

/**
 * The choice to change the lists of the other tenants in the same way. Every Hammer keeps its own list, and nothing
 * keeps them alike but the person who asks for it here. Shows nothing when there is no other list to change.
 */
export function Everywhere({ others, isChosen, onChoose }: Props) {
    const { texts, formats } = useWords();
    const words = texts.recipients;
    if (others.length === 0) {
        return null;
    }
    return (
        <Field hint={words.everywhereHint(formats.names(others.map(({ label }) => label)))}>
            <Checkbox
                label={words.everywhere}
                checked={isChosen}
                onChange={(_, { checked }) => onChoose(checked === true)}
            />
        </Field>
    );
}

type ToldProps<Answer> = { outcomes: Asked<Answer>[]; say: (answer: Answer) => string; onClose: () => void };

/** What each Hammer made of a change to its list. */
export function EverywhereAnswer<Answer>({ outcomes, say, onClose }: ToldProps<Answer>) {
    const { texts } = useWords();
    return (
        <FormDialog title={texts.recipients.result} submit={async () => undefined} onClose={onClose}>
            {outcomes.map(({ hammer, answer, error }) => (
                <Section key={hammer.name} title={hammer.label}>
                    <ErrorMessage error={error} />
                    {answer !== undefined && <Text>{say(answer)}</Text>}
                </Section>
            ))}
        </FormDialog>
    );
}
