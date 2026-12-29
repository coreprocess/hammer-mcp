import type { Azure, BanRefusal, CallerKind, Outcome, Phase, ResourceKind, StopRefusal } from '../api.ts';
import type { Appearance } from '../appearance.ts';

const addresses = (count: string, isOne: boolean) => (isOne ? '1 address' : `${count} addresses`);

export const en = {
    otherLanguage: 'Auf Deutsch umstellen',

    common: {
        cancel: 'Cancel',
        close: 'Close',
        tryAgain: 'Try again',
        loading: 'Loading',
        toBans: 'To the bans',
        page: (page: string, pages: string) => `Page ${page} of ${pages}`,
        previous: 'Previous page',
        next: 'Next page',
        reason: 'Reason',
        reasonHint: 'For the others who read the lists. It is kept with your name.',
        hammers: 'Tenants',
    },

    errors: {
        400: 'The server did not accept this.',
        403: 'Your account may not do this at this tenant. If you need it, ask an administrator for the role.',
        404: 'The console does not know this.',
        422: 'The Hammer of this tenant refused this.',
        429: 'These were too many requests. Try again in a minute.',
        502: 'The Hammer of this tenant cannot be reached at the moment.',
        503: 'This does not work at the moment. Try again shortly.',
        unknown: 'This did not work.',
        unreachable: 'The console cannot be reached.',
        signInEnded:
            'Your sign-in has ended or does not cover this tenant. Copy what you do not want to lose, then sign in again.',
        signInAgain: 'Sign in again',
        pageFailed: 'This page cannot be shown',
    } as Record<number | 'unknown' | 'unreachable' | 'signInEnded' | 'signInAgain' | 'pageFailed', string>,

    signIn: {
        running: 'Signing in',
        failed: 'The sign-in did not work',
        development: 'Development server: nobody signs in here.',
    },

    shell: {
        areas: 'Areas',
        bans: 'Bans',
        shutdown: 'Shutdown',
        ban: 'Ban IPs',
        account: (name: string) => `Account of ${name}`,
        signOut: 'Sign out',
        appearance: 'Appearance',
        appearances: { system: 'As the system', light: 'Light', dark: 'Dark' } as Record<Appearance, string>,
        notFound: 'Page not found',
        notFoundText: 'There is nothing at this address.',
    },

    kinds: { person: 'Person', application: 'Agent or application' } as Record<CallerKind, string>,

    bans: {
        title: 'Banned IPs',
        search: 'Search IP, reason or name',
        views: 'Which bans',
        inEffect: 'In effect',
        ended: 'Ended',
        ip: 'IP address',
        reason: 'Reason',
        by: 'Banned by',
        since: 'Banned',
        until: 'Until',
        endedAt: 'Ended',
        actions: 'Action',
        none: 'No IP address is banned.',
        noneEnded: 'No ban has ended yet.',
        noneFound: 'No ban matches.',
        count: (count: string, isOne: boolean, capacity: string) =>
            `${isOne ? '1 ban' : `${count} bans`}, room for ${capacity}`,
        countEnded: (count: string, isOne: boolean) => (isOne ? '1 ended ban' : `${count} ended bans`),
        guarded: 'guarded address',
        notInList: {
            no_address: 'not refused at the gateway',
            not_public: 'not refused at the gateway: no public address',
            protected: 'not refused at the gateway: the operator protects it now',
            guarded: 'not refused at the gateway: the operator guards it now',
            list_full: 'not refused at the gateway: the list was made smaller',
        } as Record<BanRefusal, string>,
        expired: 'ran out',
        unbannedBy: (name: string) => `unbanned by ${name}`,
        unban: 'Unban',
        unbanOne: (ip: string) => `Unban ${ip}`,
    },

    ban: {
        title: 'Ban IPs',
        ips: 'IP addresses',
        ipsHint:
            'Single IPv4 or IPv6 addresses, one per line, up to 500 at once. An IPv6 address is banned as its /64 network.',
        hours: 'Hours',
        hoursHint: 'The ban ends by itself after this time. At most 168 hours, which is seven days.',
        hammersHint: 'Where the addresses are banned.',
        submit: 'Ban',
        done: (count: string, isOne: boolean) => `${addresses(count, isOne)} banned`,
        result: 'What became of it',
        banned: (count: string, isOne: boolean) => `${addresses(count, isOne)} banned.`,
        kept: (count: string, isOne: boolean) =>
            `${addresses(count, isOne)} stay banned as before: the ban lasts longer than the new one would.`,
        refused: 'These were refused:',
        refusals: {
            no_address: 'not an address this Hammer bans',
            not_public: 'a private or reserved address',
            protected: 'protected, can never be banned',
            guarded: 'guarded, banned only expressly',
            list_full: 'the list of bans is full',
        } as Record<BanRefusal, string>,
        guarded:
            'Some addresses are guarded and were not banned. If you ban them anyway, nobody behind them reaches the applications any more.',
        override: 'Ban the guarded ones too',
        leave: 'Leave it',
    },

    unban: {
        title: (ip: string) => `Unban ${ip}?`,
        text: (tenant: string) => `The address reaches the applications of ${tenant} again a short time later.`,
        done: (ip: string) => `${ip} unbanned`,
    },

    shutdown: {
        title: 'Shutdown',
        explanation:
            'Hammer stops applications and clusters and never starts them by itself. What it stopped stays here until somebody starts it again, here or in Azure.',
        views: 'What to show',
        current: 'Stopped',
        history: 'History',
        stop: 'Stop something',
        startAll: 'Start all',
        start: 'Start',
        startOne: (name: string) => `Start ${name}`,
        name: 'Name',
        kind: 'Kind',
        state: 'State',
        stoppedBy: 'Stopped by',
        startedBy: 'Started by',
        since: 'Since',
        endedAt: 'Ended',
        actions: 'Action',
        none: 'Hammer has stopped nothing here.',
        noneEnded: 'Nothing is past yet.',
        count: (count: string, isOne: boolean) => (isOne ? '1 entry' : `${count} entries`),
        kinds: {
            container_app: 'Container app',
            function_app: 'Function app',
            web_app: 'Web app',
            cluster: 'Cluster',
            job: 'Job',
        } as Record<ResourceKind, string>,
        phases: {
            pending: 'Stop ordered',
            stopping: 'Stopping',
            stopped: 'Stopped',
            starting: 'Starting',
        } as Record<Phase, string>,
        azure: {
            running: 'Azure: running',
            stopped: 'Azure: stopped',
            changing: 'Azure: changing',
            draining: 'Azure: suspended, but something it started still runs',
            unknown: 'Azure: not looked at yet',
        } as Record<Azure, string>,
        runsAgain: 'Stopped by Hammer, runs again',
        stopAgain: (name: string) =>
            `${name} asked to stop it again. Hammer does so as soon as it sees it running, for 30 minutes.`,
        notBefore: (time: string) => `Starts ${time} at the earliest`,
        outcomes: {
            started: 'Started again',
            not_running: 'Did not run, left alone',
            cancelled: 'Taken back before the stop',
            gone: 'Does not exist any more',
            excluded: 'Not stopped: its subscription was excluded',
        } as Record<Outcome, string>,
        blind: 'This Hammer cannot look at Azure at the moment:',
    },

    stop: {
        title: (tenant: string) => `Stop applications of ${tenant}?`,
        text: 'Whoever uses what you stop is cut off until somebody starts it again. Hammer does not do that by itself.',
        subscriptions: 'Subscriptions',
        whole: (name: string) => `Everything in ${name}`,
        counts: (count: string, kind: string) => `${count} × ${kind}`,
        choose: 'Choose single resources',
        hide: 'Hide the resources',
        nothing: 'There is nothing here that Hammer can stop.',
        submit: 'Stop',
        done: (count: string, isOne: boolean) => (isOne ? 'Stopping 1 resource' : `Stopping ${count} resources`),
        result: 'What became of it',
        accepted: (count: string, isOne: boolean) =>
            isOne ? '1 resource is stopped now.' : `${count} resources are stopped now.`,
        already: (count: string, isOne: boolean) =>
            isOne ? '1 was stopped by Hammer before and stands.' : `${count} were stopped by Hammer before and stand.`,
        again: (count: string, isOne: boolean) =>
            isOne
                ? '1 of them ran again after Hammer had stopped it.'
                : `${count} of them ran again after Hammer had stopped them.`,
        unseen: 'Hammer stopped these before, and Azure does not say at the moment whether they still stand. Nothing is known about them now. Hammer stops them as soon as it sees them running; after 30 minutes without a look it gives up.',
        skipped: (count: string, isOne: boolean) =>
            isOne
                ? '1 more cannot be stopped by Hammer, because of the characters in its ID. Stop it in Azure.'
                : `${count} more cannot be stopped by Hammer, because of the characters in their IDs. Stop them in Azure.`,
        notStopped: 'Not stopped, because of the characters in the ID. Stop these in Azure:',
        refused: 'These were refused:',
        refusals: {
            invalid: 'no ID of a subscription or a resource',
            own_subscription: 'Hammer runs here and stops nothing in it',
            excluded_subscription: 'excluded by the operator',
            not_found: 'nothing found that can be stopped',
        } as Record<StopRefusal, string>,
    },

    start: {
        title: (name: string) => `Start ${name}?`,
        titleAll: (tenant: string) => `Start everything Hammer stopped at ${tenant}?`,
        text: 'Hammer starts only what it stopped itself. Jobs start after the other things of their subscription, a cluster half an hour after it was stopped at the earliest.',
        submit: 'Start',
        done: (count: string, isOne: boolean) => (isOne ? 'Starting 1 resource' : `Starting ${count} resources`),
        nothing: 'Nothing was left to start',
    },
};

export type Texts = typeof en;
