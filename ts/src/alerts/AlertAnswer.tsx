import { Text } from '@fluentui/react-components';
import type { Alerted } from '../api.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { named } from '../language/named.ts';
import { FormDialog } from '../ui/FormDialog.tsx';

/** Whether the call did what it was for and the people on the list are told, so that a short word is enough. */
export function isAllSaid({ outcome, sms }: Alerted, done: string): boolean {
    return outcome === done && sms === 'queued';
}

type Props = {
    title: string;
    outcomes: Readonly<Record<string, string>>;
    answer: Alerted;
    /** What to do when nobody was told. */
    advice?: string;
    onClose: () => void;
};

/** What a Hammer made of opening or ending an alert, where that is more than what was asked for. */
export function AlertAnswer({ title, outcomes, answer, advice, onClose }: Props) {
    const { texts } = useWords();
    const isUntold = answer.sms !== undefined && answer.sms !== 'queued';
    return (
        <FormDialog title={title} submit={async () => undefined} onClose={onClose}>
            <Text>{named(outcomes, answer.outcome)}</Text>
            {answer.sms !== undefined && <Text>{named(texts.sms.told, answer.sms)}</Text>}
            {isUntold && advice !== undefined && <Text>{advice}</Text>}
        </FormDialog>
    );
}
