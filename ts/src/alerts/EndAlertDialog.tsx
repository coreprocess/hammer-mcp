import { Field, Input, Text } from '@fluentui/react-components';
import { useState } from 'react';
import { type Alerted, api, type Hammer } from '../api.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { FormDialog } from '../ui/FormDialog.tsx';
import { useNotify } from '../ui/notify.tsx';
import { AlertAnswer, isAllSaid } from './AlertAnswer.tsx';

const MAX_REASON = 200;

/** `wasTold` says whether the people on the list were told about the alert. */
type Props = { hammer: Hammer; which: string; wasTold: boolean; onClose: () => void };

/** Ends one alert at one tenant: the people on the list learn that it is over, if they heard of it. */
export function EndAlertDialog({ hammer, which, wasTold, onClose }: Props) {
    const { texts } = useWords();
    const notify = useNotify();
    const [reason, setReason] = useState('');
    const [answer, setAnswer] = useState<Alerted>();
    const words = texts.endAlert;

    if (answer !== undefined) {
        return <AlertAnswer title={words.result} outcomes={words.outcomes} answer={answer} onClose={onClose} />;
    }
    return (
        <FormDialog
            title={words.title(which)}
            submitLabel={texts.alerts.end}
            submit={() => api.endAlert(hammer, which, reason)}
            onDone={(ended) => {
                if (ended.outcome === 'ended' && ended.sms === undefined) {
                    notify(words.doneUntold(ended.key));
                    onClose();
                    return;
                }
                if (!isAllSaid(ended, 'ended')) {
                    setAnswer(ended);
                    return;
                }
                notify(texts.sms.after(words.done(ended.key), texts.sms.told.queued));
                onClose();
            }}
            onClose={onClose}
        >
            <Text>{wasTold ? words.text(hammer.label) : words.textUntold}</Text>
            <Field label={texts.common.reason} hint={words.reasonHint} required>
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
