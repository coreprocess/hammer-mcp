// What the pages read from the Hammers. Each Hammer is asked by itself, so one that does not answer holds no other up.

import { keepPreviousData, queryOptions } from '@tanstack/react-query';
import {
    type AlertList,
    api,
    type BanFilter,
    type Hammer,
    type Paging,
    type RecipientList,
    type StoppedList,
    type Tally,
} from './api.ts';

const SOON_MS = 4_000;
const LATER_MS = 30_000;

/** Whether something is under way that people wait for. */
function isMoving(list?: StoppedList) {
    return list?.entries.some(({ phase }) => phase !== undefined && phase !== 'stopped') ?? false;
}

/** For so long a Hammer asks whether a message arrived. After that one a carrier says nothing about stays as it is. */
const ASKED_FOR_MS = 30 * 60_000;

/** Whether something about a message of this time can still change soon. */
function isRecent(since: string) {
    return Date.now() - Date.parse(since) < ASKED_FOR_MS;
}

/** Whether messages are still on their way. */
function isOnTheWay(tally: Tally | undefined, since: string) {
    return tally !== undefined && (tally.pending > 0 || (tally.sent > 0 && isRecent(since)));
}

function isTelling(list?: AlertList) {
    const isUnderWay = ({ sms, end_sms, opened_at, ended_at }: AlertList['entries'][number]) =>
        isOnTheWay(sms, opened_at) || isOnTheWay(end_sms, ended_at ?? opened_at);
    return list?.entries.some(isUnderWay) ?? false;
}

function isSending(list?: RecipientList) {
    const isUnderWay = ({ last }: RecipientList['recipients'][number]) =>
        last?.stage === 'queued' || (last?.stage === 'sent' && isRecent(last.at));
    return list?.recipients.some(isUnderWay) ?? false;
}

export function bansQuery(hammer: Hammer, filter: BanFilter) {
    return queryOptions({
        queryKey: [hammer.name, 'bans', filter],
        queryFn: () => api.bans(hammer, filter),
        placeholderData: keepPreviousData,
        refetchInterval: LATER_MS,
    });
}

export function stoppedQuery(hammer: Hammer, ended: boolean, paging: Paging) {
    return queryOptions({
        queryKey: [hammer.name, 'stopped', ended, paging],
        queryFn: () => api.stopped(hammer, ended, paging),
        placeholderData: keepPreviousData,
        refetchInterval: ({ state }) => (isMoving(state.data) ? SOON_MS : LATER_MS),
    });
}

/** What can be stopped: the subscriptions, or everything in one of them. Asked anew whenever somebody looks. */
export function targetsQuery(hammer: Hammer, subscription?: string) {
    return queryOptions({
        queryKey: [hammer.name, 'targets', subscription ?? null],
        queryFn: () => api.targets(hammer, subscription),
        gcTime: 0,
    });
}

export function alertsQuery(hammer: Hammer, ended: boolean, paging: Paging) {
    return queryOptions({
        queryKey: [hammer.name, 'alerts', ended, paging],
        queryFn: () => api.alerts(hammer, ended, paging),
        placeholderData: keepPreviousData,
        refetchInterval: ({ state }) => (isTelling(state.data) ? SOON_MS : LATER_MS),
    });
}

/** Who is told at one tenant. Only whoever may keep the list gets an answer. */
export function recipientsQuery(hammer: Hammer) {
    return queryOptions({
        queryKey: [hammer.name, 'recipients'],
        queryFn: () => api.recipients(hammer),
        refetchInterval: ({ state }) => (isSending(state.data) ? SOON_MS : LATER_MS),
    });
}
