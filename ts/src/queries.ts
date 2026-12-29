// What the pages read from the Hammers. Each Hammer is asked by itself, so one that does not answer holds no other up.

import { keepPreviousData, queryOptions } from '@tanstack/react-query';
import { api, type BanFilter, type Hammer, type Paging, type StoppedList } from './api.ts';

const SOON_MS = 4_000;
const LATER_MS = 30_000;

/** Whether something is under way that people wait for. */
function isMoving(list?: StoppedList) {
    return list?.entries.some(({ phase }) => phase !== undefined && phase !== 'stopped') ?? false;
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
