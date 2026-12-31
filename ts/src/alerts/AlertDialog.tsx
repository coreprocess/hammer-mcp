import { Field, Input, Text, Textarea } from '@fluentui/react-components';
import { useState } from 'react';
import { type Alerted, api, type Hammer } from '../api.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { FormDialog } from '../ui/FormDialog.tsx';
import { useNotify } from '../ui/notify.tsx';
import { AlertAnswer, isAllSaid } from './AlertAnswer.tsx';
import { smsLengthOf } from './sms.ts';

const MAX_KEY = 40;
const MAX_TEXT = 300;
const MAX_REASON = 200;
/** What a key is made of. */
const KEY = '[A-Za-z0-9_.:#\\/\\-]+';

/** Asks what to tell the people on the list of one tenant, and then tells what the Hammer made of it. */
export function AlertDialog({ hammer, onClose }: { hammer: Hammer; onClose: () => void }) {
    const { texts, formats } = useWords();
    const notify = useNotify();
    const [key, setKey] = useState('');
    const [text, setText] = useState('');
    const [reason, setReason] = useState('');
    const [answer, setAnswer] = useState<Alerted>();
    const words = texts.alert;

    if (answer !== undefined) {
        return (
            <AlertAnswer
                title={words.result}
                outcomes={words.outcomes}
                answer={answer}
                advice={words.again}
                onClose={onClose}
            />
        );
    }
    const { parts, foreign } = smsLengthOf(text);
    const count = words.length(formats.number(text.length), formats.number(MAX_TEXT));
    const length = parts > 1 ? words.inParts(count, formats.number(parts)) : count;
    return (
        <FormDialog
            title={words.title(hammer.label)}
            submitLabel={words.submit}
            isDanger
            submit={() => api.alert(hammer, { key, text, reason })}
            onDone={(alerted) => {
                if (!isAllSaid(alerted, 'opened')) {
                    setAnswer(alerted);
                    return;
                }
                notify(texts.sms.after(words.done(alerted.key), texts.sms.told.queued));
                onClose();
            }}
            onClose={onClose}
        >
            <Text>{words.text}</Text>
            <Field label={words.key} hint={words.keyHint} required>
                <Input
                    value={key}
                    onChange={(_, { value }) => setKey(value)}
                    maxLength={MAX_KEY}
                    pattern={KEY}
                    title={words.keyHint}
                    spellCheck={false}
                    required
                    autoFocus
                />
            </Field>
            <Field
                label={words.message}
                hint={words.messageHint}
                validationState="none"
                validationMessage={foreign === undefined ? length : words.withForeign(length, foreign)}
                required
            >
                <Textarea
                    value={text}
                    // an SMS of Hammer is one line
                    onChange={(_, { value }) => setText(value.replace(/[\r\n]+/g, ' '))}
                    maxLength={MAX_TEXT}
                    rows={4}
                    resize="vertical"
                    required
                />
            </Field>
            <Field label={texts.common.reason} hint={texts.common.reasonHint} required>
                <Input value={reason} onChange={(_, { value }) => setReason(value)} maxLength={MAX_REASON} required />
            </Field>
        </FormDialog>
    );
}
