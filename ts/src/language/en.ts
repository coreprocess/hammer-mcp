import type {
    AddOutcome,
    AlertOutcome,
    Azure,
    BanRefusal,
    CallerKind,
    EndOutcome,
    NoticeKind,
    Outcome,
    Phase,
    Queueing,
    RemoveOutcome,
    ResourceKind,
    Stage,
    StopRefusal,
    TestOutcome,
    Why,
} from '../api.ts';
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
        alerts: 'Alerts',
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

    sms: {
        told: {
            queued: 'The people on the list are told by SMS.',
            limit: 'Nobody is told by SMS: this Hammer sent too many in the last hour.',
            no_recipients: 'Nobody is told by SMS: nobody is on the list.',
        } as Record<Queueing, string>,
        after: (done: string, told: string) => `${done}. ${told}`,
        delivered: (delivered: string, recipients: string) => `${delivered} of ${recipients} delivered`,
        pending: (count: string) => `${count} not sent yet`,
        sent: (count: string) => `${count} on the way`,
        failed: (count: string) => `${count} failed`,
        notSent: {
            limit: 'Not sent, too many SMS in the last hour',
            no_recipients: 'Not sent, nobody was on the list',
        } as Record<Exclude<Queueing, 'queued'>, string>,
        forgotten: 'Not kept any more',
    },

    alerts: {
        title: 'Alerts',
        explanation:
            'An alert reaches the people on the list of a tenant by SMS, at once and at any hour. It stays open until somebody ends it; then they are told that it is over. Hammer tells them, too, when something is stopped or started.',
        views: 'What to show',
        open: 'Open',
        ended: 'Ended',
        recipients: 'Recipients',
        notSetUp: 'Alerts are not set up at this tenant.',
        raise: 'Open an alert',
        alert: 'Alert',
        openedBy: 'Opened by',
        since: 'Opened',
        openedAt: (time: string) => `opened ${time}`,
        sms: 'SMS',
        endedBy: 'Ended by',
        endedAt: 'Ended',
        actions: 'Action',
        end: 'End',
        endOne: (key: string) => `End ${key}`,
        none: 'No alert is open.',
        noneEnded: 'No alert has ended yet.',
        count: (count: string, isOne: boolean) => (isOne ? '1 open alert' : `${count} open alerts`),
        countEnded: (count: string, isOne: boolean) => (isOne ? '1 ended alert' : `${count} ended alerts`),
        onList: (count: string, isOne: boolean) =>
            isOne ? '1 person is on the list.' : `${count} people are on the list.`,
        nobodyOnList: 'Nobody is on the list: an alert reaches no phone.',
        onOpening: 'Alert',
        onEnd: 'End',
    },

    alert: {
        title: (tenant: string) => `Open an alert at ${tenant}?`,
        text: 'Every person on the list of this tenant gets your text as an SMS, at once and at any hour. An alert is for what cannot wait until the morning.',
        key: 'Key',
        keyHint:
            'What the alert is called, such as the number of the case: letters, digits and - _ . : # /. There is one open alert per key.',
        message: 'Text',
        messageHint:
            'Hammer puts its name in front and changes nothing else. Above 160 characters with that name, or 70 with a character outside the SMS alphabet, it is sent in several parts.',
        length: (count: string, most: string) => `${count} of ${most} characters`,
        inParts: (length: string, parts: string) => `${length}, sent in at least ${parts} parts`,
        withForeign: (length: string, character: string) => `${length}. “${character}” is outside the SMS alphabet.`,
        submit: 'Alert',
        done: (key: string) => `Alert ${key} opened`,
        result: 'What became of it',
        outcomes: {
            opened: 'The alert is open.',
            already_open: 'An alert with this key is open already. Nothing was sent again.',
        } as Record<AlertOutcome, string>,
        again: 'Open it again with the same key as soon as that is mended: then it is sent.',
    },

    endAlert: {
        title: (key: string) => `End the alert ${key}?`,
        text: (tenant: string) => `The people on the list of ${tenant} get an SMS that it is over.`,
        textUntold: 'Nobody was told about this alert, so nobody is told that it is over either.',
        reasonHint: 'The people on the list read it in the SMS, with your name.',
        done: (key: string) => `Alert ${key} ended`,
        doneUntold: (key: string) => `Alert ${key} ended. Nobody had been told about it, so no SMS was sent.`,
        result: 'What became of it',
        outcomes: {
            ended: 'The alert is ended.',
            not_open: 'No alert with this key is open any more.',
        } as Record<EndOutcome, string>,
    },

    recipients: {
        explanation:
            'These people get an SMS when an alert is opened or ended, when something is stopped or started, and when something Hammer stopped does not stay so. Each tenant has its own list.',
        notAllowed: 'Your sign-in may not see who is on the list of this tenant.',
        add: 'Add a recipient',
        name: 'Name',
        number: 'Number',
        addedBy: 'Added by',
        last: 'Last SMS',
        actions: 'Actions',
        none: 'Nobody is on the list.',
        count: (count: string, isOne: boolean, capacity: string) =>
            `${isOne ? '1 recipient' : `${count} recipients`}, at most ${capacity}`,
        noLast: 'None yet',
        kinds: {
            stop: 'Stop',
            start: 'Start',
            alert: 'Alert',
            alert_ended: 'End of an alert',
            stuck: 'A stop does not get through',
            unseen: 'A stop was given up',
            runs_again: 'Something runs again',
            test: 'Test',
        } as Record<NoticeKind, string>,
        stages: {
            queued: 'waiting',
            sent: 'on the way',
            delivered: 'delivered',
            failed: 'failed',
        } as Record<Stage, string>,
        whys: {
            refused: 'the provider refused it',
            undelivered: 'it did not arrive',
            no_answer: 'the provider did not answer',
            late: 'it could not be sent in time',
            removed: 'removed from the list before it was sent',
        } as Record<Why, string>,
        code: (code: string) => `code ${code}`,
        test: 'Test SMS',
        testOne: (name: string) => `Send a test SMS to ${name}`,
        remove: 'Remove',
        removeOne: (name: string) => `Remove ${name}`,
        differs: (tenant: string) => `This list differs from the one of ${tenant}.`,
        missingHere: 'Missing here:',
        missingThere: (tenant: string) => `Missing at ${tenant}:`,
        everywhere: 'At all tenants that have alerts',
        everywhereHint: (tenants: string) => `Also at ${tenants}.`,
        result: 'What became of it',
    },

    addRecipient: {
        title: (tenant: string) => `Add a recipient at ${tenant}`,
        text: 'Whoever is on the list gets an SMS at any hour. Add only people who know that, and send a test afterwards.',
        name: 'Name',
        number: 'Mobile number',
        numberHint: 'In the international form: + and 8 to 15 digits, such as +44 7700 900123.',
        submit: 'Add',
        done: (name: string) => `${name} added`,
        outcomes: { added: 'Added.' } as Record<Exclude<AddOutcome, 'already'>, string>,
        already: (name: string) => `Was on the list already, as ${name}.`,
    },

    removeRecipient: {
        title: (name: string) => `Remove ${name} from the list?`,
        text: (number: string, tenant: string) => `${number} gets no SMS of ${tenant} any more.`,
        done: (name: string) => `${name} removed`,
        outcomes: { removed: 'Removed.', not_listed: 'Was not on the list.' } as Record<RemoveOutcome, string>,
    },

    testSms: {
        title: (name: string) => `Send a test SMS to ${name}?`,
        text: (number: string, tenant: string) =>
            `${number} gets an SMS that says that the alerts of ${tenant} reach this number. It counts towards the limit of the hour.`,
        submit: 'Send',
        done: (name: string) => `The test SMS to ${name} is on its way`,
        result: 'What became of it',
        outcomes: {
            queued: 'The test SMS is on its way.',
            limit: 'Not sent: this Hammer sent too many SMS in the last hour.',
            not_listed: 'Not sent: this number is not on the list any more.',
        } as Record<TestOutcome, string>,
    },
};

export type Texts = typeof en;
