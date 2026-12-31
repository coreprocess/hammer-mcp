import {
    Button,
    MessageBar,
    MessageBarBody,
    MessageBarTitle,
    makeStyles,
    Text,
    tokens,
} from '@fluentui/react-components';
import { useQueries, useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { ApiError, type Hammer, isToolMissing, type Recipient } from '../api.ts';
import { capitalised } from '../language/formats.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { named } from '../language/named.ts';
import { recipientsQuery } from '../queries.ts';
import { usePerson } from '../signin/SignInContext.ts';
import { type Column, DataTable } from '../ui/DataTable.tsx';
import { EmptyNote } from '../ui/EmptyNote.tsx';
import { Loaded } from '../ui/Loaded.tsx';
import { Section } from '../ui/Section.tsx';
import { TwoLines } from '../ui/TwoLines.tsx';
import { useLayoutStyles } from '../ui/useLayoutStyles.ts';
import { AddRecipientDialog } from './AddRecipientDialog.tsx';
import { differenceOf, type Listed } from './compare.ts';
import { RemoveRecipientDialog } from './RemoveRecipientDialog.tsx';
import { TestSmsDialog } from './TestSmsDialog.tsx';

const useStyles = makeStyles({
    name: { fontWeight: tokens.fontWeightSemibold },
    number: { fontVariantNumeric: 'tabular-nums', whiteSpace: 'nowrap' },
    failed: { color: tokens.colorStatusDangerForeground1 },
    actions: { display: 'inline-flex', flexWrap: 'wrap', gap: '8px' },
    refusal: { display: 'block', marginTop: '4px' },
});

/** What the Hammer says when it refuses to show its list: only the missing role is a reason for that. */
function refusalOf(error: unknown): string | undefined {
    const isRefused = error instanceof ApiError && (error.status === 403 || error.status === 422);
    return isRefused ? error.message : undefined;
}

type Row = Omit<Recipient, 'id'> & { id: string };
type OtherList = { hammer: Hammer; recipients: Listed[] };

/** The lists of the other tenants, as far as they have alerts and the person may read them. */
function useOtherLists(hammer: Hammer): OtherList[] {
    const { hammers } = usePerson();
    const others = hammers.filter(({ name }) => name !== hammer.name);
    return useQueries({
        queries: others.map((other) => recipientsQuery(other)),
        combine: (lists) =>
            others.flatMap((other, index) => {
                const list = lists[index]?.data;
                return list === undefined ? [] : [{ hammer: other, recipients: list.recipients }];
            }),
    });
}

/** How the last message to a number went. */
function Last({ last }: { last: Recipient['last'] }) {
    const styles = useStyles();
    const { texts, formats } = useWords();
    const words = texts.recipients;
    if (last === undefined) {
        return words.noLast;
    }
    const { kind, at, stage, why, code } = last;
    const more = [
        ...(why === undefined ? [] : [named(words.whys, why)]),
        ...(code === undefined ? [] : [words.code(`${code}`)]),
    ];
    const how = more.length === 0 ? named(words.stages, stage) : `${named(words.stages, stage)} (${more.join(', ')})`;
    return (
        <TwoLines
            first={
                <>
                    {named(words.kinds, kind)}:{' '}
                    <span className={stage === 'failed' ? styles.failed : undefined}>{how}</span>
                </>
            }
            second={capitalised(formats.moment(at))}
        />
    );
}

function useColumns(onTest: (recipient: Listed) => void, onRemove: (recipient: Listed) => void): Column<Row>[] {
    const styles = useStyles();
    const { texts, formats } = useWords();
    const words = texts.recipients;
    return [
        { label: words.name, width: 18, cell: ({ name }) => <span className={styles.name}>{name}</span> },
        { label: words.number, width: 17, cell: ({ number }) => <span className={styles.number}>{number}</span> },
        {
            label: words.addedBy,
            width: 19,
            cell: ({ added_by, added_at }) => (
                <TwoLines first={added_by.name} second={capitalised(formats.moment(added_at))} />
            ),
        },
        { label: words.last, width: 24, cell: ({ last }) => <Last last={last} /> },
        {
            label: words.actions,
            width: 22,
            isPlain: true,
            cell: ({ name, number }) => (
                <span className={styles.actions}>
                    <Button size="small" aria-label={words.testOne(name)} onClick={() => onTest({ name, number })}>
                        {words.test}
                    </Button>
                    <Button size="small" aria-label={words.removeOne(name)} onClick={() => onRemove({ name, number })}>
                        {words.remove}
                    </Button>
                </span>
            ),
        },
    ];
}

/** Says where this list and that of another tenant are not alike. Shows nothing while they are. */
function Differences({ here, other }: { here: Listed[]; other: OtherList }) {
    const { texts, formats } = useWords();
    const words = texts.recipients;
    const difference = differenceOf(here, other.recipients);
    if (difference === undefined) {
        return null;
    }
    const { label } = other.hammer;
    const listed = (people: Listed[]) => formats.names(people.map(({ name, number }) => `${name} (${number})`));
    return (
        <MessageBar intent="info" layout="multiline">
            <MessageBarBody>
                <MessageBarTitle>{words.differs(label)}</MessageBarTitle>
                {difference.missingHere.length > 0 && (
                    <div>
                        {words.missingHere} {listed(difference.missingHere)}
                    </div>
                )}
                {difference.missingThere.length > 0 && (
                    <div>
                        {words.missingThere(label)} {listed(difference.missingThere)}
                    </div>
                )}
            </MessageBarBody>
        </MessageBar>
    );
}

/** Who is told at one tenant, for whoever may keep its list. */
export function RecipientSection({ hammer }: { hammer: Hammer }) {
    const styles = useStyles();
    const layout = useLayoutStyles();
    const { texts, formats } = useWords();
    const [isAdding, setIsAdding] = useState(false);
    const [testing, setTesting] = useState<Listed>();
    const [removing, setRemoving] = useState<Listed>();
    const query = useQuery(recipientsQuery(hammer));
    const otherLists = useOtherLists(hammer);
    const columns = useColumns(setTesting, setRemoving);
    const words = texts.recipients;
    // neither a tenant without alerts nor a list that is not for this person is something that went wrong
    if (isToolMissing(query.error)) {
        return (
            <Section title={hammer.label}>
                <EmptyNote>{texts.alerts.notSetUp}</EmptyNote>
            </Section>
        );
    }
    const refusal = refusalOf(query.error);
    if (refusal !== undefined) {
        return (
            <Section title={hammer.label}>
                <EmptyNote>
                    {words.notAllowed}
                    <span className={`${layout.small} ${styles.refusal}`} lang="en">
                        {refusal}
                    </span>
                </EmptyNote>
            </Section>
        );
    }
    const others = otherLists.map((other) => other.hammer);
    return (
        <Section title={hammer.label} actions={<Button onClick={() => setIsAdding(true)}>{words.add}</Button>}>
            <Loaded query={query}>
                {({ recipients, capacity }) => (
                    <>
                        {recipients.length === 0 ? (
                            <EmptyNote>{words.none}</EmptyNote>
                        ) : (
                            <>
                                <DataTable
                                    label={`${texts.alerts.recipients}: ${hammer.label}`}
                                    columns={columns}
                                    items={recipients.map((recipient) => ({ ...recipient, id: `${recipient.id}` }))}
                                />
                                <Text className={layout.quiet} role="status">
                                    {words.count(
                                        formats.number(recipients.length),
                                        recipients.length === 1,
                                        formats.number(capacity)
                                    )}
                                </Text>
                            </>
                        )}
                        {otherLists.map((other) => (
                            <Differences key={other.hammer.name} here={recipients} other={other} />
                        ))}
                    </>
                )}
            </Loaded>
            {isAdding && <AddRecipientDialog hammer={hammer} others={others} onClose={() => setIsAdding(false)} />}
            {testing !== undefined && (
                <TestSmsDialog hammer={hammer} recipient={testing} onClose={() => setTesting(undefined)} />
            )}
            {removing !== undefined && (
                <RemoveRecipientDialog
                    hammer={hammer}
                    others={others}
                    recipient={removing}
                    onClose={() => setRemoving(undefined)}
                />
            )}
        </Section>
    );
}
