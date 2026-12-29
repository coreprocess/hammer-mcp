import { Button, makeStyles, Tab, TabList, Text, tokens } from '@fluentui/react-components';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import type { Ban, Hammer } from '../api.ts';
import { capitalised } from '../language/formats.ts';
import { useWords } from '../language/LanguageContext.tsx';
import { named } from '../language/named.ts';
import { bansQuery } from '../queries.ts';
import { usePerson } from '../signin/SignInContext.ts';
import { type Column, DataTable } from '../ui/DataTable.tsx';
import { EmptyNote } from '../ui/EmptyNote.tsx';
import { Loaded } from '../ui/Loaded.tsx';
import { Page } from '../ui/Page.tsx';
import { Pager } from '../ui/Pager.tsx';
import { SearchField } from '../ui/SearchField.tsx';
import { Section } from '../ui/Section.tsx';
import { TwoLines } from '../ui/TwoLines.tsx';
import { useLayoutStyles } from '../ui/useLayoutStyles.ts';
import { UnbanDialog } from './UnbanDialog.tsx';

const useStyles = makeStyles({
    ip: { fontWeight: tokens.fontWeightSemibold, fontVariantNumeric: 'tabular-nums' },
    bar: { display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: '12px', minHeight: '32px' },
});

function useColumns(ended: boolean, onUnban: (ip: string) => void): Column<Ban>[] {
    const styles = useStyles();
    const { texts, formats } = useWords();
    const words = texts.bans;
    const moment = (time: string) => capitalised(formats.moment(time));
    const shared: Column<Ban>[] = [
        {
            label: words.ip,
            // an IPv6 network is up to 24 characters long
            width: 20,
            cell: ({ ip, guarded, not_in_list }) => {
                // a ban the gateway does not get is the more important thing to know about it
                const note = not_in_list === undefined ? guarded && words.guarded : named(words.notInList, not_in_list);
                const address = <span className={styles.ip}>{ip}</span>;
                return note === false ? address : <TwoLines first={address} second={note} />;
            },
        },
        { label: words.reason, width: 22, cell: ({ reason }) => reason },
        {
            label: words.by,
            width: 18,
            cell: ({ by }) => <TwoLines first={by.name} second={named(texts.kinds, by.kind)} />,
        },
        { label: words.since, width: 14, cell: ({ banned_at }) => moment(banned_at) },
    ];
    if (ended) {
        const how = ({ end = 'expired', unbanned_by, unban_reason }: Ban) =>
            end === 'unbanned' && unbanned_by !== undefined
                ? `${words.unbannedBy(unbanned_by.name)}: ${unban_reason ?? ''}`
                : named({ expired: words.expired }, end);
        const endedAt: Column<Ban> = {
            label: words.endedAt,
            width: 26,
            cell: (ban) => <TwoLines first={moment(ban.ended_at ?? ban.until)} second={how(ban)} />,
        };
        return [...shared, endedAt];
    }
    return [
        ...shared,
        { label: words.until, width: 14, cell: ({ until }) => moment(until) },
        {
            label: words.actions,
            width: 12,
            isPlain: true,
            cell: ({ ip }) => (
                <Button size="small" aria-label={words.unbanOne(ip)} onClick={() => onUnban(ip)}>
                    {words.unban}
                </Button>
            ),
        },
    ];
}

type SectionProps = { hammer: Hammer; search: string; ended: boolean };

/** The bans of one tenant. */
function BanSection({ hammer, search, ended }: SectionProps) {
    const styles = useStyles();
    const layout = useLayoutStyles();
    const { texts, formats } = useWords();
    const [page, setPage] = useState(1);
    const [unbanning, setUnbanning] = useState<string>();
    const query = useQuery(bansQuery(hammer, { search, ended, page }));
    const columns = useColumns(ended, setUnbanning);
    const words = texts.bans;
    return (
        <Section title={hammer.label}>
            <Loaded query={query}>
                {({ entries, total, page: shown, pages, capacity }) => {
                    if (total === 0) {
                        const none = ended ? words.noneEnded : words.none;
                        return <EmptyNote>{search === '' ? none : words.noneFound}</EmptyNote>;
                    }
                    const count = [formats.number(total), total === 1] as const;
                    return (
                        <>
                            <DataTable
                                label={`${words.title}: ${hammer.label}`}
                                columns={columns}
                                // an address can have been banned more than once
                                items={entries.map((ban) => ({ ...ban, id: `${ban.ip} ${ban.banned_at}` }))}
                            />
                            <div className={styles.bar}>
                                <Text className={layout.quiet} role="status">
                                    {ended
                                        ? words.countEnded(...count)
                                        : words.count(...count, formats.number(capacity))}
                                </Text>
                                <Pager page={shown} pages={pages} onPage={setPage} />
                            </div>
                        </>
                    );
                }}
            </Loaded>
            {unbanning !== undefined && (
                <UnbanDialog hammer={hammer} ip={unbanning} onClose={() => setUnbanning(undefined)} />
            )}
        </Section>
    );
}

export function BansPage() {
    const layout = useLayoutStyles();
    const { texts } = useWords();
    const { hammers } = usePerson();
    const [search, setSearch] = useState('');
    const [ended, setEnded] = useState(false);
    const words = texts.bans;
    return (
        <Page
            title={words.title}
            actions={
                <div className={layout.rowCentered}>
                    <TabList
                        aria-label={words.views}
                        size="small"
                        selectedValue={ended ? 'ended' : 'inEffect'}
                        onTabSelect={(_, { value }) => setEnded(value === 'ended')}
                    >
                        <Tab value="inEffect">{words.inEffect}</Tab>
                        <Tab value="ended">{words.ended}</Tab>
                    </TabList>
                    <SearchField label={words.search} onSearch={setSearch} />
                </div>
            }
        >
            {hammers.map((hammer) => (
                // another search or another view starts on the first page
                <BanSection key={`${hammer.name} ${ended} ${search}`} hammer={hammer} search={search} ended={ended} />
            ))}
        </Page>
    );
}
