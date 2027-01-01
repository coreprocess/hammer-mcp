import { Button, Checkbox, Field, Input, makeStyles, Text, tokens } from '@fluentui/react-components';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { api, type Hammer, type StopResult, type TargetGroup } from '../api.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { named } from '../language/named.ts';
import { targetsQuery } from '../queries.ts';
import { Choices } from '../ui/Choices.tsx';
import { EmptyNote } from '../ui/EmptyNote.tsx';
import { FormDialog } from '../ui/FormDialog.tsx';
import { Loaded } from '../ui/Loaded.tsx';
import { useNotify } from '../ui/notify.tsx';
import { Refusals } from '../ui/Refusals.tsx';
import { useLayoutStyles } from '../ui/useLayoutStyles.ts';

const MAX_REASON = 200;
/** The order in which the kinds are counted; kinds of a later Hammer follow. */
const KINDS: readonly string[] = ['container_app', 'job', 'function_app', 'web_app', 'cluster'];

const useStyles = makeStyles({
    group: {
        display: 'flex',
        flexDirection: 'column',
        gap: '4px',
        padding: '8px 12px',
        border: `1px solid ${tokens.colorNeutralStroke2}`,
        borderRadius: tokens.borderRadiusMedium,
    },
    resources: { display: 'flex', flexDirection: 'column', paddingLeft: '28px' },
    choose: { alignSelf: 'flex-start' },
});

type Choice = { subscriptions: string[]; resources: string[] };
type GroupProps = { hammer: Hammer; group: TargetGroup; choice: Choice; onChoose: (choice: Choice) => void };

/** One subscription: all of it, or single resources of it. */
function Group({ hammer, group, choice, onChoose }: GroupProps) {
    const styles = useStyles();
    const layout = useLayoutStyles();
    const { texts, formats } = useWords();
    const [isOpen, setIsOpen] = useState(false);
    const resources = useQuery({ ...targetsQuery(hammer, group.id), enabled: isOpen });
    const words = texts.stop;
    const isWhole = choice.subscriptions.includes(group.id);
    const others = Object.keys(group.counts).filter((kind) => !KINDS.includes(kind));
    const counts = [...KINDS, ...others.sort()].flatMap((kind) => {
        const count = group.counts[kind] ?? 0;
        return count === 0 ? [] : [words.counts(formats.number(count), named(texts.shutdown.kinds, kind))];
    });
    const toggle = (list: string[], id: string, isChosen: boolean) =>
        isChosen ? [...list, id] : list.filter((one) => one !== id);
    return (
        <div className={styles.group}>
            <Checkbox
                label={words.whole(group.name)}
                checked={isWhole}
                onChange={(_, { checked }) =>
                    onChoose({ ...choice, subscriptions: toggle(choice.subscriptions, group.id, checked === true) })
                }
            />
            <Text className={layout.small}>{formats.names(counts)}</Text>
            {group.skipped > 0 && (
                <Text className={layout.small}>
                    {words.skipped(formats.number(group.skipped), group.skipped === 1)}
                </Text>
            )}
            <Button className={styles.choose} size="small" appearance="subtle" onClick={() => setIsOpen(!isOpen)}>
                {isOpen ? words.hide : words.choose}
            </Button>
            {isOpen && (
                <Loaded query={resources}>
                    {({ subscriptions }) => (
                        <div className={styles.resources}>
                            {(subscriptions[0]?.resources ?? []).map(({ id, name, kind }) => (
                                <Checkbox
                                    key={id}
                                    label={`${name} (${named(texts.shutdown.kinds, kind)})`}
                                    // what is stopped with the whole subscription needs no choice of its own
                                    checked={isWhole || choice.resources.includes(id)}
                                    disabled={isWhole}
                                    onChange={(_, { checked }) =>
                                        onChoose({
                                            ...choice,
                                            resources: toggle(choice.resources, id, checked === true),
                                        })
                                    }
                                />
                            ))}
                        </div>
                    )}
                </Loaded>
            )}
        </div>
    );
}

/** Asks what to stop at one tenant, and then tells what the Hammer made of it. */
export function StopDialog({ hammer, onClose }: { hammer: Hammer; onClose: () => void }) {
    const layout = useLayoutStyles();
    const { texts, formats } = useWords();
    const notify = useNotify();
    const targets = useQuery(targetsQuery(hammer));
    const [choice, setChoice] = useState<Choice>({ subscriptions: [], resources: [] });
    const [reason, setReason] = useState('');
    const [result, setResult] = useState<StopResult>();
    const words = texts.stop;
    const count = (number: number) => [formats.number(number), number === 1] as const;

    if (result !== undefined) {
        const again = result.accepted.filter((one) => one.again).length;
        return (
            <FormDialog key="answer" title={words.result} submit={async () => undefined} onClose={onClose}>
                <Text>{words.accepted(...count(result.accepted.length))}</Text>
                {result.sms !== undefined && <Text>{named(texts.sms.told, result.sms)}</Text>}
                {again > 0 && <Text>{words.again(...count(again))}</Text>}
                {result.already.length > 0 && <Text>{words.already(...count(result.already.length))}</Text>}
                {result.unseen.length > 0 && (
                    <>
                        <Text>{words.unseen}</Text>
                        <Refusals items={result.unseen.map((id) => ({ what: id }))} />
                    </>
                )}
                {result.skipped.length > 0 && (
                    <>
                        <Text>{words.notStopped}</Text>
                        <Refusals items={result.skipped.map((id) => ({ what: id }))} />
                    </>
                )}
                {result.refused.length > 0 && (
                    <>
                        <Text>{words.refused}</Text>
                        <Refusals
                            items={result.refused.map(({ target, code }) => ({
                                what: target,
                                why: named(words.refusals, code),
                            }))}
                        />
                    </>
                )}
            </FormDialog>
        );
    }
    const isChosen = choice.subscriptions.length > 0 || choice.resources.length > 0;
    return (
        <FormDialog
            key="question"
            title={words.title(hammer.label)}
            submitLabel={isChosen ? words.submit : undefined}
            isDanger
            submit={() => api.stop(hammer, { ...choice, reason })}
            onDone={(answer) => {
                if (answer.accepted.length > 0) {
                    const done = words.done(...count(answer.accepted.length));
                    // a Hammer that tells people by SMS says whether it does so for this stop
                    notify(answer.sms === undefined ? done : texts.sms.after(done, named(texts.sms.told, answer.sms)));
                }
                const isAllSaid =
                    answer.already.length === 0 &&
                    answer.unseen.length === 0 &&
                    answer.refused.length === 0 &&
                    answer.skipped.length === 0 &&
                    answer.accepted.every((one) => !one.again);
                if (isAllSaid) {
                    onClose();
                } else {
                    setResult(answer);
                }
            }}
            onClose={onClose}
        >
            <Text>{words.text}</Text>
            <Loaded query={targets}>
                {({ subscriptions }) =>
                    subscriptions.length === 0 ? (
                        <EmptyNote>{words.nothing}</EmptyNote>
                    ) : (
                        <Choices label={words.subscriptions}>
                            <div className={layout.column}>
                                {subscriptions.map((group) => (
                                    <Group
                                        key={group.id}
                                        hammer={hammer}
                                        group={group}
                                        choice={choice}
                                        onChoose={setChoice}
                                    />
                                ))}
                            </div>
                        </Choices>
                    )
                }
            </Loaded>
            <Field label={texts.common.reason} hint={texts.common.reasonHint} required>
                <Input value={reason} onChange={(_, { value }) => setReason(value)} maxLength={MAX_REASON} required />
            </Field>
        </FormDialog>
    );
}
