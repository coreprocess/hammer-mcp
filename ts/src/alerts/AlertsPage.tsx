import { Button, makeStyles, Tab, TabList, Text, tokens } from '@fluentui/react-components';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { type Alert, type Hammer, isToolMissing } from '../api.ts';
import { capitalised } from '../language/formats.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { alertsQuery } from '../queries.ts';
import { usePerson } from '../signin/SignInContext.ts';
import { type Column, DataTable } from '../ui/DataTable.tsx';
import { EmptyNote } from '../ui/EmptyNote.tsx';
import { Loaded } from '../ui/Loaded.tsx';
import { Page } from '../ui/Page.tsx';
import { Pager } from '../ui/Pager.tsx';
import { Section } from '../ui/Section.tsx';
import { TwoLines } from '../ui/TwoLines.tsx';
import { useLayoutStyles } from '../ui/useLayoutStyles.ts';
import { AlertDialog } from './AlertDialog.tsx';
import { Delivery } from './Delivery.tsx';
import { EndAlertDialog } from './EndAlertDialog.tsx';
import { RecipientSection } from './RecipientSection.tsx';

const useStyles = makeStyles({
    key: { fontWeight: tokens.fontWeightSemibold },
    bar: { display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: '4px 12px', minHeight: '32px' },
    both: { display: 'inline-flex', flexDirection: 'column', alignItems: 'flex-start', gap: '4px' },
});

const VIEWS = ['open', 'ended', 'recipients'] as const;
type View = (typeof VIEWS)[number];

type Row = Alert & { id: string };

/** An alert to end. The Hammer may not keep its messages any more: then the people were told. */
type Ending = { key: string; wasTold: boolean };

function useColumns(ended: boolean, onEnd: (ending: Ending) => void): Column<Row>[] {
    const styles = useStyles();
    const { texts, formats } = useWords();
    const words = texts.alerts;
    const shared: Column<Row>[] = [
        {
            label: words.alert,
            width: ended ? 26 : 32,
            cell: ({ key, text }) => <TwoLines first={<span className={styles.key}>{key}</span>} second={text} />,
        },
        {
            label: words.openedBy,
            width: ended ? 18 : 22,
            cell: ({ by, reason }) => <TwoLines first={by.name} second={reason} />,
        },
    ];
    if (ended) {
        return [
            ...shared,
            {
                label: words.endedBy,
                width: 18,
                cell: ({ ended_by, end_reason }) => <TwoLines first={ended_by?.name ?? ''} second={end_reason ?? ''} />,
            },
            {
                label: words.endedAt,
                width: 16,
                cell: ({ ended_at, opened_at }) => (
                    <TwoLines
                        first={ended_at === undefined ? '' : capitalised(formats.moment(ended_at))}
                        second={words.openedAt(formats.moment(opened_at))}
                    />
                ),
            },
            {
                label: words.sms,
                width: 22,
                cell: ({ sms, end_sms }) => (
                    <span className={styles.both}>
                        <Delivery tally={sms} about={words.onOpening} />
                        {/* nobody is told the end of what nobody heard of */}
                        {(sms === undefined || sms.sms === 'queued') && (
                            <Delivery tally={end_sms} about={words.onEnd} />
                        )}
                    </span>
                ),
            },
        ];
    }
    return [
        ...shared,
        { label: words.since, width: 14, cell: ({ opened_at }) => capitalised(formats.moment(opened_at)) },
        { label: words.sms, width: 20, cell: ({ sms }) => <Delivery tally={sms} /> },
        {
            label: words.actions,
            width: 12,
            isPlain: true,
            cell: ({ key, sms }) => (
                <Button
                    size="small"
                    aria-label={words.endOne(key)}
                    onClick={() => onEnd({ key, wasTold: sms === undefined || sms.sms === 'queued' })}
                >
                    {words.end}
                </Button>
            ),
        },
    ];
}

/** A key can have been used for more than one alert, so a row of the past is told apart by its end, too. */
const row = (alert: Alert): Row => ({ ...alert, id: `${alert.key} ${alert.ended_at ?? ''}` });

/** The alerts of one tenant that are open, or those that are over. */
function AlertSection({ hammer, ended }: { hammer: Hammer; ended: boolean }) {
    const styles = useStyles();
    const layout = useLayoutStyles();
    const { texts, formats } = useWords();
    const [page, setPage] = useState(1);
    const [isOpening, setIsOpening] = useState(false);
    const [ending, setEnding] = useState<Ending>();
    const query = useQuery(alertsQuery(hammer, ended, { page }));
    const columns = useColumns(ended, setEnding);
    const words = texts.alerts;
    // a tenant without alerts is nothing that went wrong
    if (isToolMissing(query.error)) {
        return (
            <Section title={hammer.label}>
                <EmptyNote>{words.notSetUp}</EmptyNote>
            </Section>
        );
    }
    const actions = !ended && <Button onClick={() => setIsOpening(true)}>{words.raise}</Button>;
    return (
        <Section title={hammer.label} actions={actions}>
            <Loaded query={query}>
                {({ entries, total, page: shown, pages, recipients }) => {
                    const count = [formats.number(total), total === 1] as const;
                    return (
                        <>
                            {total === 0 ? (
                                <EmptyNote>{ended ? words.noneEnded : words.none}</EmptyNote>
                            ) : (
                                <DataTable
                                    label={`${words.title}: ${hammer.label}`}
                                    columns={columns}
                                    items={entries.map(row)}
                                />
                            )}
                            <div className={styles.bar}>
                                {total > 0 && (
                                    <Text className={layout.quiet} role="status">
                                        {ended ? words.countEnded(...count) : words.count(...count)}
                                    </Text>
                                )}
                                <Text className={layout.quiet}>
                                    {recipients === 0
                                        ? words.nobodyOnList
                                        : words.onList(formats.number(recipients), recipients === 1)}
                                </Text>
                                <Pager page={shown} pages={pages} onPage={setPage} />
                            </div>
                        </>
                    );
                }}
            </Loaded>
            {isOpening && <AlertDialog hammer={hammer} onClose={() => setIsOpening(false)} />}
            {ending !== undefined && (
                <EndAlertDialog
                    hammer={hammer}
                    which={ending.key}
                    wasTold={ending.wasTold}
                    onClose={() => setEnding(undefined)}
                />
            )}
        </Section>
    );
}

export function AlertsPage() {
    const layout = useLayoutStyles();
    const { texts } = useWords();
    const { hammers } = usePerson();
    const [view, setView] = useState<View>('open');
    const words = texts.alerts;
    return (
        <Page
            title={words.title}
            actions={
                <TabList
                    aria-label={words.views}
                    size="small"
                    selectedValue={view}
                    onTabSelect={(_, { value }) => setView(VIEWS.find((one) => one === value) ?? 'open')}
                >
                    <Tab value="open">{words.open}</Tab>
                    <Tab value="ended">{words.ended}</Tab>
                    <Tab value="recipients">{words.recipients}</Tab>
                </TabList>
            }
        >
            <Text className={layout.quiet}>
                {view === 'recipients' ? texts.recipients.explanation : words.explanation}
            </Text>
            {hammers.map((hammer) =>
                view === 'recipients' ? (
                    <RecipientSection key={hammer.name} hammer={hammer} />
                ) : (
                    // another view starts on the first page
                    <AlertSection key={`${hammer.name} ${view}`} hammer={hammer} ended={view === 'ended'} />
                )
            )}
        </Page>
    );
}
