import type { Texts } from './en.ts';

const addresses = (count: string, isOne: boolean) => (isOne ? '1 Adresse' : `${count} Adressen`);

export const de: Texts = {
    otherLanguage: 'Switch to English',

    common: {
        cancel: 'Abbrechen',
        close: 'Schließen',
        tryAgain: 'Erneut versuchen',
        loading: 'Wird geladen',
        toBans: 'Zu den Sperren',
        page: (page, pages) => `Seite ${page} von ${pages}`,
        previous: 'Vorherige Seite',
        next: 'Nächste Seite',
        reason: 'Grund',
        reasonHint: 'Für die anderen, die die Listen lesen. Er wird mit deinem Namen festgehalten.',
        hammers: 'Tenants',
    },

    errors: {
        400: 'Der Server hat das nicht angenommen.',
        403: 'Dein Konto darf das bei diesem Tenant nicht. Wenn du es brauchst, bitte einen Administrator um die Rolle.',
        404: 'Die Konsole kennt das nicht.',
        422: 'Der Hammer dieses Tenants hat das abgelehnt.',
        429: 'Das waren zu viele Anfragen. Versuch es in einer Minute noch einmal.',
        502: 'Der Hammer dieses Tenants ist gerade nicht erreichbar.',
        503: 'Das geht gerade nicht. Versuch es gleich noch einmal.',
        unknown: 'Das hat nicht funktioniert.',
        unreachable: 'Die Konsole ist nicht erreichbar.',
        signInEnded:
            'Deine Anmeldung ist abgelaufen oder gilt für diesen Tenant nicht. Kopiere, was du nicht verlieren willst, und melde dich dann neu an.',
        signInAgain: 'Neu anmelden',
        pageFailed: 'Diese Seite kann nicht angezeigt werden',
    },

    signIn: {
        running: 'Anmeldung läuft',
        failed: 'Die Anmeldung hat nicht funktioniert',
        development: 'Entwicklungsserver: Hier meldet sich niemand an.',
    },

    shell: {
        areas: 'Bereiche',
        bans: 'Sperren',
        shutdown: 'Abschalten',
        ban: 'IPs sperren',
        account: (name) => `Konto von ${name}`,
        signOut: 'Abmelden',
        appearance: 'Darstellung',
        appearances: { system: 'Wie das System', light: 'Hell', dark: 'Dunkel' },
        notFound: 'Seite nicht gefunden',
        notFoundText: 'Unter dieser Adresse gibt es nichts.',
    },

    kinds: { person: 'Mensch', application: 'Agent oder Anwendung' },

    bans: {
        title: 'Gesperrte IPs',
        search: 'IP, Grund oder Name suchen',
        views: 'Welche Sperren',
        inEffect: 'Wirksam',
        ended: 'Beendet',
        ip: 'IP-Adresse',
        reason: 'Grund',
        by: 'Gesperrt von',
        since: 'Gesperrt',
        until: 'Bis',
        endedAt: 'Beendet',
        actions: 'Aktion',
        none: 'Es ist keine IP-Adresse gesperrt.',
        noneEnded: 'Bisher ist keine Sperre beendet.',
        noneFound: 'Keine Sperre passt dazu.',
        count: (count, isOne, capacity) => `${isOne ? '1 Sperre' : `${count} Sperren`}, Platz für ${capacity}`,
        countEnded: (count, isOne) => (isOne ? '1 beendete Sperre' : `${count} beendete Sperren`),
        guarded: 'behütete Adresse',
        notInList: {
            no_address: 'wird am Gateway nicht abgewiesen',
            not_public: 'wird am Gateway nicht abgewiesen: keine öffentliche Adresse',
            protected: 'wird am Gateway nicht abgewiesen: Der Betreiber schützt sie inzwischen',
            guarded: 'wird am Gateway nicht abgewiesen: Der Betreiber behütet sie inzwischen',
            list_full: 'wird am Gateway nicht abgewiesen: Die Liste wurde verkleinert',
        },
        expired: 'abgelaufen',
        unbannedBy: (name) => `entsperrt von ${name}`,
        unban: 'Entsperren',
        unbanOne: (ip) => `${ip} entsperren`,
    },

    ban: {
        title: 'IPs sperren',
        ips: 'IP-Adressen',
        ipsHint:
            'Einzelne IPv4- oder IPv6-Adressen, eine pro Zeile, bis zu 500 auf einmal. Eine IPv6-Adresse wird als ihr /64-Netz gesperrt.',
        hours: 'Stunden',
        hoursHint: 'Nach dieser Zeit endet die Sperre von selbst. Höchstens 168 Stunden, das sind sieben Tage.',
        hammersHint: 'Wo die Adressen gesperrt werden.',
        submit: 'Sperren',
        done: (count, isOne) => `${addresses(count, isOne)} gesperrt`,
        result: 'Was daraus geworden ist',
        banned: (count, isOne) => `${addresses(count, isOne)} gesperrt.`,
        kept: (count, isOne) =>
            isOne
                ? '1 Adresse bleibt gesperrt wie bisher: Die Sperre dauert länger, als es die neue täte.'
                : `${count} Adressen bleiben gesperrt wie bisher: Die Sperren dauern länger, als es die neue täte.`,
        refused: 'Diese wurden abgelehnt:',
        refusals: {
            no_address: 'keine Adresse, die dieser Hammer sperrt',
            not_public: 'eine private oder reservierte Adresse',
            protected: 'geschützt, kann nie gesperrt werden',
            guarded: 'behütet, wird nur ausdrücklich gesperrt',
            list_full: 'die Liste der Sperren ist voll',
        },
        guarded:
            'Einige Adressen sind behütet und wurden nicht gesperrt. Wenn du sie trotzdem sperrst, erreicht dahinter niemand mehr die Anwendungen.',
        override: 'Die behüteten auch sperren',
        leave: 'So lassen',
    },

    unban: {
        title: (ip) => `${ip} entsperren?`,
        text: (tenant) => `Die Adresse erreicht die Anwendungen von ${tenant} kurze Zeit später wieder.`,
        done: (ip) => `${ip} entsperrt`,
    },

    shutdown: {
        title: 'Abschalten',
        explanation:
            'Hammer stoppt Anwendungen und Cluster und startet sie nie von selbst. Was er gestoppt hat, steht hier, bis es jemand wieder startet, hier oder in Azure.',
        views: 'Was angezeigt wird',
        current: 'Gestoppt',
        history: 'Verlauf',
        stop: 'Etwas stoppen',
        startAll: 'Alles starten',
        start: 'Starten',
        startOne: (name) => `${name} starten`,
        name: 'Name',
        kind: 'Art',
        state: 'Zustand',
        stoppedBy: 'Gestoppt von',
        startedBy: 'Gestartet von',
        since: 'Seit',
        endedAt: 'Beendet',
        actions: 'Aktion',
        none: 'Hammer hat hier nichts gestoppt.',
        noneEnded: 'Bisher ist nichts vergangen.',
        count: (count, isOne) => (isOne ? '1 Eintrag' : `${count} Einträge`),
        kinds: {
            container_app: 'Container App',
            function_app: 'Function App',
            web_app: 'Web App',
            cluster: 'Cluster',
            job: 'Job',
        },
        phases: {
            pending: 'Stopp beauftragt',
            stopping: 'Wird gestoppt',
            stopped: 'Gestoppt',
            starting: 'Wird gestartet',
        },
        azure: {
            running: 'Azure: läuft',
            stopped: 'Azure: gestoppt',
            changing: 'Azure: im Wechsel',
            draining: 'Azure: angehalten, aber Gestartetes läuft noch',
            unknown: 'Azure: noch nicht nachgesehen',
        },
        runsAgain: 'Von Hammer gestoppt, läuft wieder',
        stopAgain: (name) =>
            `${name} hat erneut um den Stopp gebeten. Hammer stoppt, sobald er sie laufen sieht, 30 Minuten lang.`,
        notBefore: (time) => `Startet frühestens ${time}`,
        outcomes: {
            started: 'Wieder gestartet',
            not_running: 'Lief nicht, in Ruhe gelassen',
            cancelled: 'Vor dem Stopp zurückgenommen',
            gone: 'Gibt es nicht mehr',
            excluded: 'Nicht gestoppt: Subscription wurde ausgenommen',
        },
        blind: 'Dieser Hammer kann gerade nicht in Azure nachsehen:',
    },

    stop: {
        title: (tenant) => `Anwendungen von ${tenant} stoppen?`,
        text: 'Wer nutzt, was du stoppst, ist abgeschnitten, bis es jemand wieder startet. Hammer tut das nicht von selbst.',
        subscriptions: 'Subscriptions',
        whole: (name) => `Alles in ${name}`,
        counts: (count, kind) => `${count} × ${kind}`,
        choose: 'Einzelne Ressourcen wählen',
        hide: 'Ressourcen ausblenden',
        nothing: 'Hier gibt es nichts, was Hammer stoppen kann.',
        submit: 'Stoppen',
        done: (count, isOne) => (isOne ? '1 Ressource wird gestoppt' : `${count} Ressourcen werden gestoppt`),
        result: 'Was daraus geworden ist',
        accepted: (count, isOne) =>
            isOne ? '1 Ressource wird jetzt gestoppt.' : `${count} Ressourcen werden jetzt gestoppt.`,
        already: (count, isOne) =>
            isOne
                ? '1 hatte Hammer schon gestoppt, und sie steht.'
                : `${count} hatte Hammer schon gestoppt, und sie stehen.`,
        again: (count, isOne) =>
            isOne
                ? '1 davon lief wieder, nachdem Hammer sie gestoppt hatte.'
                : `${count} davon liefen wieder, nachdem Hammer sie gestoppt hatte.`,
        unseen: 'Diese hatte Hammer schon gestoppt, und Azure sagt gerade nicht, ob sie noch stehen. Ihr Stand ist unbekannt. Hammer stoppt sie, sobald er sie laufen sieht; nach 30 Minuten ohne Blick gibt er auf.',
        skipped: (count, isOne) =>
            isOne
                ? '1 weitere kann Hammer nicht stoppen, wegen der Zeichen in ihrer ID. Stoppe sie in Azure.'
                : `${count} weitere kann Hammer nicht stoppen, wegen der Zeichen in ihren IDs. Stoppe sie in Azure.`,
        notStopped: 'Nicht gestoppt, wegen der Zeichen in der ID. Stoppe diese in Azure:',
        refused: 'Diese wurden abgelehnt:',
        refusals: {
            invalid: 'keine ID einer Subscription oder Ressource',
            own_subscription: 'hier läuft Hammer und stoppt nichts',
            excluded_subscription: 'vom Betreiber ausgenommen',
            not_found: 'nichts gefunden, was gestoppt werden kann',
        },
    },

    start: {
        title: (name) => `${name} starten?`,
        titleAll: (tenant) => `Alles starten, was Hammer bei ${tenant} gestoppt hat?`,
        text: 'Hammer startet nur, was er selbst gestoppt hat. Jobs starten nach den anderen Dingen ihrer Subscription, ein Cluster frühestens eine halbe Stunde nach dem Stopp.',
        submit: 'Starten',
        done: (count, isOne) => (isOne ? '1 Ressource wird gestartet' : `${count} Ressourcen werden gestartet`),
        nothing: 'Es war nichts mehr zu starten',
    },
};
