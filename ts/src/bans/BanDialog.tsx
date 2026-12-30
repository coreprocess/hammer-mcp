import { Checkbox, Field, Input, makeStyles, Text, Textarea, tokens } from '@fluentui/react-components';
import { useState } from 'react';
import { api } from '../api.ts';
import { askEach } from '../askEach.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { named } from '../language/named.ts';
import { usePerson } from '../signin/SignInContext.ts';
import { Choices } from '../ui/Choices.tsx';
import { ErrorMessage } from '../ui/ErrorMessage.tsx';
import { FormDialog } from '../ui/FormDialog.tsx';
import { useNotify } from '../ui/notify.tsx';
import { Refusals } from '../ui/Refusals.tsx';
import { Section } from '../ui/Section.tsx';
import { useLayoutStyles } from '../ui/useLayoutStyles.ts';
import { addressesIn } from './addresses.ts';
import { bannedIn, guardedIn, isComplete, type Outcome } from './outcomes.ts';

const MAX_REASON = 200;
const MAX_HOURS = 168;
const DEFAULT_HOURS = 24;

const useStyles = makeStyles({
    addresses: { fontFamily: tokens.fontFamilyMonospace },
    hours: { width: '120px' },
});

/** Asks what to ban and where, and then tells what each Hammer made of it. */
export function BanDialog({ onClose }: { onClose: () => void }) {
    const styles = useStyles();
    const layout = useLayoutStyles();
    const { texts, formats } = useWords();
    const { hammers } = usePerson();
    const notify = useNotify();
    const [chosen, setChosen] = useState(() => hammers.map(({ name }) => name));
    const [addresses, setAddresses] = useState('');
    const [hours, setHours] = useState(`${DEFAULT_HOURS}`);
    const [reason, setReason] = useState('');
    const [outcomes, setOutcomes] = useState<Outcome[]>();
    const words = texts.ban;
    const count = (number: number) => [formats.number(number), number === 1] as const;

    const tell = (results: Outcome[]) => {
        const banned = bannedIn(results);
        if (banned > 0) {
            notify(words.done(...count(banned)));
        }
    };
    const finish = (results: Outcome[]) => {
        tell(results);
        if (isComplete(results)) {
            onClose();
        } else {
            setOutcomes(results);
        }
    };

    if (outcomes !== undefined) {
        const guarded = guardedIn(outcomes);
        const override = () =>
            askEach(
                guarded.map(({ hammer }) => hammer),
                (hammer) => {
                    const ips = guarded.find((one) => one.hammer === hammer)?.ips ?? [];
                    return api.ban(hammer, { ips, hours: Number(hours), reason, allow_guarded: true });
                }
            );
        return (
            <FormDialog
                key="answer"
                title={words.result}
                submitLabel={guarded.length > 0 ? words.override : undefined}
                cancelLabel={words.leave}
                isDanger
                submit={override}
                onDone={finish}
                onClose={onClose}
            >
                {outcomes.map(({ hammer, answer, error }) => (
                    <Section key={hammer.name} title={hammer.label}>
                        <ErrorMessage error={error} />
                        {answer !== undefined && (
                            <>
                                <Text>{words.banned(...count(answer.banned.length))}</Text>
                                {answer.kept.length > 0 && <Text>{words.kept(...count(answer.kept.length))}</Text>}
                                {answer.refused.length > 0 && (
                                    <>
                                        <Text>{words.refused}</Text>
                                        <Refusals
                                            items={answer.refused.map(({ ip, code }) => ({
                                                what: ip,
                                                why: named(words.refusals, code),
                                            }))}
                                        />
                                    </>
                                )}
                            </>
                        )}
                    </Section>
                ))}
                {guarded.length > 0 && <Text>{words.guarded}</Text>}
            </FormDialog>
        );
    }
    const toggle = (name: string, isChosen: boolean) =>
        setChosen((known) => (isChosen ? [...known, name] : known.filter((one) => one !== name)));
    const ban = () =>
        askEach(
            hammers.filter(({ name }) => chosen.includes(name)),
            (hammer) => api.ban(hammer, { ips: addressesIn(addresses), hours: Number(hours), reason })
        );
    return (
        <FormDialog
            key="question"
            title={words.title}
            submitLabel={words.submit}
            submit={ban}
            onDone={finish}
            onClose={onClose}
        >
            <Field label={words.ips} hint={words.ipsHint} required>
                <Textarea
                    className={styles.addresses}
                    value={addresses}
                    onChange={(_, { value }) => setAddresses(value)}
                    rows={6}
                    resize="vertical"
                    spellCheck={false}
                    required
                    autoFocus
                />
            </Field>
            <Field label={words.hours} hint={words.hoursHint} required>
                <Input
                    className={styles.hours}
                    type="number"
                    min={1}
                    max={MAX_HOURS}
                    step={1}
                    value={hours}
                    onChange={(_, { value }) => setHours(value)}
                    required
                />
            </Field>
            <Field label={texts.common.reason} hint={texts.common.reasonHint} required>
                <Input value={reason} onChange={(_, { value }) => setReason(value)} maxLength={MAX_REASON} required />
            </Field>
            {hammers.length > 1 && (
                <Choices label={texts.common.hammers} hint={words.hammersHint}>
                    <div className={layout.rowCentered}>
                        {hammers.map(({ name, label }) => (
                            <Checkbox
                                key={name}
                                label={label}
                                checked={chosen.includes(name)}
                                onChange={(_, { checked }) => toggle(name, checked === true)}
                            />
                        ))}
                    </div>
                </Choices>
            )}
        </FormDialog>
    );
}
