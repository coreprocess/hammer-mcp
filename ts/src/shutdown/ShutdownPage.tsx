import {
    Badge,
    type BadgeProps,
    Button,
    MessageBar,
    MessageBarBody,
    makeStyles,
    Tab,
    TabList,
    Text,
    tokens,
} from '@fluentui/react-components';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import type { Hammer, Order, Phase, Stopped } from '../api.ts';
import { capitalised } from '../language/formats.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { named } from '../language/named.ts';
import { stoppedQuery } from '../queries.ts';
import { usePerson } from '../signin/SignInContext.ts';
import { type Column, DataTable } from '../ui/DataTable.tsx';
import { EmptyNote } from '../ui/EmptyNote.tsx';
import { Loaded } from '../ui/Loaded.tsx';
import { Page } from '../ui/Page.tsx';
import { Pager } from '../ui/Pager.tsx';
import { Section } from '../ui/Section.tsx';
import { TwoLines } from '../ui/TwoLines.tsx';
import { useLayoutStyles } from '../ui/useLayoutStyles.ts';
import { StartDialog, type Which } from './StartDialog.tsx';
import { StopDialog } from './StopDialog.tsx';

const useStyles = makeStyles({
    name: { fontWeight: tokens.fontWeightSemibold },
    state: { display: 'flex', flexDirection: 'column', alignItems: 'flex-start', gap: '4px' },
    bar: { display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: '12px', minHeight: '32px' },
    error: { color: tokens.colorStatusDangerForeground1, overflowWrap: 'anywhere' },
    blind: { whiteSpace: 'pre-wrap', overflowWrap: 'anywhere' },
});

/** A phase this page does not know is shown like one in which something is under way. */
const COLORS: Record<Phase, BadgeProps['color']> & Record<string, BadgeProps['color']> = {
    pending: 'informative',
    stopping: 'informative',
    stopped: 'severe',
    starting: 'informative',
};

/** Where one resource stands: what Hammer wants of it, and what Azure says. */
function State({ entry }: { entry: Stopped }) {
    const styles = useStyles();
    const layout = useLayoutStyles();
    const { texts, formats } = useWords();
    const words = texts.shutdown;
    const { phase = 'stopped', azure = 'unknown', runs_again, starts_not_before, stop_again, error } = entry;
    // while it stands as Hammer left it, Azure has nothing to add
    const isAsExpected = phase === 'stopped' && azure === 'stopped';
    return (
        <span className={styles.state}>
            {runs_again ? (
                <Badge appearance="tint" color="warning">
                    {words.runsAgain}
                </Badge>
            ) : (
                <Badge appearance="tint" color={COLORS[phase] ?? 'informative'}>
                    {named(words.phases, phase)}
                </Badge>
            )}
            {!isAsExpected && !runs_again && <span className={layout.small}>{named(words.azure, azure)}</span>}
            {stop_again !== undefined && <span className={layout.small}>{words.stopAgain(stop_again.by.name)}</span>}
            {starts_not_before !== undefined && (
                <span className={layout.small}>{words.notBefore(formats.moment(starts_not_before))}</span>
            )}
            {error !== undefined && (
                <span className={styles.error} lang="en">
                    {error}
                </span>
            )}
        </span>
    );
}

function useColumns(ended: boolean, onStart: (which: Which) => void): Column<Stopped>[] {
    const styles = useStyles();
    const { texts, formats } = useWords();
    const words = texts.shutdown;
    const moment = (time: string) => capitalised(formats.moment(time));
    const order = ({ by, reason }: Order) => <TwoLines first={by.name} second={reason} />;
    const shared: Column<Stopped>[] = [
        {
            label: words.name,
            width: 22,
            cell: ({ name, subscription }) => (
                <TwoLines first={<span className={styles.name}>{name}</span>} second={subscription} />
            ),
        },
        { label: words.kind, width: 12, cell: ({ kind }) => named(words.kinds, kind) },
    ];
    if (ended) {
        return [
            ...shared,
            { label: words.state, width: 18, cell: ({ outcome }) => (outcome ? named(words.outcomes, outcome) : '') },
            { label: words.stoppedBy, width: 18, cell: ({ stop }) => order(stop) },
            { label: words.startedBy, width: 16, cell: ({ start }) => (start ? order(start) : '–') },
            { label: words.endedAt, width: 14, cell: ({ ended_at }) => (ended_at ? moment(ended_at) : '') },
        ];
    }
    return [
        ...shared,
        { label: words.state, width: 22, cell: (entry) => <State entry={entry} /> },
        { label: words.stoppedBy, width: 20, cell: ({ stop }) => order(stop) },
        { label: words.since, width: 13, cell: ({ stop }) => moment(stop.at) },
        {
            label: words.actions,
            width: 11,
            isPlain: true,
            cell: ({ id, name, phase }) => (
                <Button
                    size="small"
                    aria-label={words.startOne(name)}
                    disabled={phase === 'starting'}
                    onClick={() => onStart({ id, name })}
                >
                    {words.start}
                </Button>
            ),
        },
    ];
}

/** What was stopped twice is past twice, so a row of the history is told apart by its end, too. */
const past = (entry: Stopped): Stopped => ({ ...entry, id: `${entry.id} ${entry.ended_at}` });

/** What Hammer stopped at one tenant, or what is past there. */
function StoppedSection({ hammer, ended }: { hammer: Hammer; ended: boolean }) {
    const styles = useStyles();
    const layout = useLayoutStyles();
    const { texts, formats } = useWords();
    const [page, setPage] = useState(1);
    const [starting, setStarting] = useState<Which>();
    const [isStopping, setIsStopping] = useState(false);
    const query = useQuery(stoppedQuery(hammer, ended, { page }));
    const columns = useColumns(ended, setStarting);
    const words = texts.shutdown;
    const hasEntries = (query.data?.total ?? 0) > 0;
    const actions = !ended && (
        <>
            {hasEntries && <Button onClick={() => setStarting('all')}>{words.startAll}</Button>}
            <Button onClick={() => setIsStopping(true)}>{words.stop}</Button>
        </>
    );
    return (
        <Section title={hammer.label} actions={actions}>
            <Loaded query={query}>
                {({ entries, total, page: shown, pages, error }) => (
                    <>
                        {error !== undefined && (
                            <MessageBar intent="warning" layout="multiline">
                                <MessageBarBody className={styles.blind}>
                                    {words.blind} <span lang="en">{error}</span>
                                </MessageBarBody>
                            </MessageBar>
                        )}
                        {total === 0 ? (
                            <EmptyNote>{ended ? words.noneEnded : words.none}</EmptyNote>
                        ) : (
                            <>
                                <DataTable
                                    label={`${words.title}: ${hammer.label}`}
                                    columns={columns}
                                    items={ended ? entries.map(past) : entries}
                                />
                                <div className={styles.bar}>
                                    <Text className={layout.quiet} role="status">
                                        {words.count(formats.number(total), total === 1)}
                                    </Text>
                                    <Pager page={shown} pages={pages} onPage={setPage} />
                                </div>
                            </>
                        )}
                    </>
                )}
            </Loaded>
            {starting !== undefined && (
                <StartDialog hammer={hammer} which={starting} onClose={() => setStarting(undefined)} />
            )}
            {isStopping && <StopDialog hammer={hammer} onClose={() => setIsStopping(false)} />}
        </Section>
    );
}

export function ShutdownPage() {
    const layout = useLayoutStyles();
    const { texts } = useWords();
    const { hammers } = usePerson();
    const [ended, setEnded] = useState(false);
    const words = texts.shutdown;
    return (
        <Page
            title={words.title}
            actions={
                <TabList
                    aria-label={words.views}
                    size="small"
                    selectedValue={ended ? 'history' : 'current'}
                    onTabSelect={(_, { value }) => setEnded(value === 'history')}
                >
                    <Tab value="current">{words.current}</Tab>
                    <Tab value="history">{words.history}</Tab>
                </TabList>
            }
        >
            <Text className={layout.quiet}>{words.explanation}</Text>
            {hammers.map((hammer) => (
                <StoppedSection key={`${hammer.name} ${ended}`} hammer={hammer} ended={ended} />
            ))}
        </Page>
    );
}
