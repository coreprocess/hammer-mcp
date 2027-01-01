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
        alerts: 'Alarme',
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

    sms: {
        told: {
            queued: 'Die Personen auf der Liste erfahren es per SMS.',
            limit: 'Niemand erfährt es per SMS: Dieser Hammer hat in der letzten Stunde zu viele gesendet.',
            no_recipients: 'Niemand erfährt es per SMS: Auf der Liste steht niemand.',
        },
        after: (done, told) => `${done}. ${told}`,
        delivered: (delivered, recipients) => `${delivered} von ${recipients} zugestellt`,
        pending: (count) => `${count} noch nicht gesendet`,
        sent: (count) => `${count} unterwegs`,
        failed: (count) => `${count} fehlgeschlagen`,
        notSent: {
            limit: 'Nicht gesendet, zu viele SMS in der letzten Stunde',
            no_recipients: 'Nicht gesendet, auf der Liste stand niemand',
        },
        forgotten: 'Nicht mehr aufbewahrt',
    },

    alerts: {
        title: 'Alarme',
        explanation:
            'Ein Alarm erreicht die Personen auf der Liste eines Tenants per SMS, sofort und zu jeder Uhrzeit. Er bleibt offen, bis ihn jemand beendet; dann erfahren sie, dass er vorbei ist. Hammer sagt ihnen auch, wenn etwas gestoppt oder gestartet wird.',
        views: 'Was angezeigt wird',
        open: 'Offen',
        ended: 'Beendet',
        recipients: 'Empfänger',
        notSetUp: 'Bei diesem Tenant sind keine Alarme eingerichtet.',
        raise: 'Alarm auslösen',
        alert: 'Alarm',
        openedBy: 'Ausgelöst von',
        since: 'Ausgelöst',
        openedAt: (time) => `ausgelöst ${time}`,
        sms: 'SMS',
        endedBy: 'Beendet von',
        endedAt: 'Beendet',
        actions: 'Aktion',
        end: 'Beenden',
        endOne: (key) => `${key} beenden`,
        none: 'Es ist kein Alarm offen.',
        noneEnded: 'Bisher ist kein Alarm beendet.',
        count: (count, isOne) => (isOne ? '1 offener Alarm' : `${count} offene Alarme`),
        countEnded: (count, isOne) => (isOne ? '1 beendeter Alarm' : `${count} beendete Alarme`),
        onList: (count, isOne) => (isOne ? '1 Person steht auf der Liste.' : `${count} Personen stehen auf der Liste.`),
        nobodyOnList: 'Auf der Liste steht niemand: Ein Alarm erreicht kein Telefon.',
        onOpening: 'Alarm',
        onEnd: 'Ende',
    },

    alert: {
        title: (tenant) => `Alarm bei ${tenant} auslösen?`,
        text: 'Jede Person auf der Liste dieses Tenants bekommt deinen Text als SMS, sofort und zu jeder Uhrzeit. Ein Alarm ist für das, was nicht bis zum Morgen warten kann.',
        key: 'Schlüssel',
        keyHint:
            'Wie der Alarm heißt, etwa die Nummer des Falls: Buchstaben, Ziffern und - _ . : # /. Je Schlüssel gibt es einen offenen Alarm.',
        message: 'Text',
        messageHint:
            'Hammer setzt seinen Namen davor und ändert sonst nichts. Über 160 Zeichen mit diesem Namen, oder 70 mit einem Zeichen außerhalb des SMS-Alphabets, wird er in mehreren Teilen gesendet.',
        length: (count, most) => `${count} von ${most} Zeichen`,
        inParts: (length, parts) => `${length}, gesendet in mindestens ${parts} Teilen`,
        withForeign: (length, character) => `${length}. „${character}“ liegt außerhalb des SMS-Alphabets.`,
        submit: 'Alarmieren',
        done: (key) => `Alarm ${key} ausgelöst`,
        result: 'Was daraus geworden ist',
        outcomes: {
            opened: 'Der Alarm ist offen.',
            already_open: 'Ein Alarm mit diesem Schlüssel ist schon offen. Es wurde nichts erneut gesendet.',
        },
        again: 'Löse ihn mit demselben Schlüssel noch einmal aus, sobald das behoben ist: Dann wird er gesendet.',
    },

    endAlert: {
        title: (key) => `Alarm ${key} beenden?`,
        text: (tenant) => `Die Personen auf der Liste von ${tenant} bekommen eine SMS, dass er vorbei ist.`,
        textUntold: 'Von diesem Alarm hat niemand erfahren, deshalb erfährt auch niemand, dass er vorbei ist.',
        reasonHint: 'Die Personen auf der Liste lesen ihn in der SMS, mit deinem Namen.',
        done: (key) => `Alarm ${key} beendet`,
        doneUntold: (key) => `Alarm ${key} beendet. Von ihm hatte niemand erfahren, deshalb wurde keine SMS gesendet.`,
        result: 'Was daraus geworden ist',
        outcomes: {
            ended: 'Der Alarm ist beendet.',
            not_open: 'Es ist kein Alarm mit diesem Schlüssel mehr offen.',
        },
    },

    recipients: {
        explanation:
            'Diese Personen bekommen eine SMS, wenn ein Alarm ausgelöst oder beendet wird, wenn etwas gestoppt oder gestartet wird und wenn etwas, das Hammer gestoppt hat, nicht so bleibt. Jeder Tenant hat seine eigene Liste.',
        notAllowed: 'Mit deiner Anmeldung darfst du nicht sehen, wer auf der Liste dieses Tenants steht.',
        add: 'Empfänger hinzufügen',
        name: 'Name',
        number: 'Nummer',
        addedBy: 'Hinzugefügt von',
        last: 'Letzte SMS',
        actions: 'Aktionen',
        none: 'Auf der Liste steht niemand.',
        count: (count, isOne, capacity) => `${isOne ? '1 Empfänger' : `${count} Empfänger`}, höchstens ${capacity}`,
        noLast: 'Noch keine',
        kinds: {
            stop: 'Stopp',
            start: 'Start',
            alert: 'Alarm',
            alert_ended: 'Ende eines Alarms',
            stuck: 'Ein Stopp kommt nicht durch',
            unseen: 'Ein Stopp wurde aufgegeben',
            runs_again: 'Etwas läuft wieder',
            test: 'Probe',
        },
        stages: {
            queued: 'wartet',
            sent: 'unterwegs',
            delivered: 'zugestellt',
            failed: 'fehlgeschlagen',
        },
        whys: {
            refused: 'der Anbieter hat sie abgelehnt',
            undelivered: 'sie ist nicht angekommen',
            no_answer: 'der Anbieter hat nicht geantwortet',
            late: 'sie konnte nicht rechtzeitig gesendet werden',
            removed: 'vor dem Senden von der Liste entfernt',
        },
        code: (code) => `Code ${code}`,
        test: 'Probe-SMS',
        testOne: (name) => `Probe-SMS an ${name} senden`,
        remove: 'Entfernen',
        removeOne: (name) => `${name} entfernen`,
        differs: (tenant) => `Diese Liste weicht von der von ${tenant} ab.`,
        missingHere: 'Fehlt hier:',
        missingThere: (tenant) => `Fehlt bei ${tenant}:`,
        everywhere: 'Bei allen Tenants, die Alarme haben',
        everywhereHint: (tenants) => `Auch bei ${tenants}.`,
        result: 'Was daraus geworden ist',
    },

    addRecipient: {
        title: (tenant) => `Empfänger bei ${tenant} hinzufügen`,
        text: 'Wer auf der Liste steht, bekommt zu jeder Uhrzeit SMS. Füge nur Personen hinzu, die das wissen, und sende danach eine Probe.',
        name: 'Name',
        number: 'Mobilnummer',
        numberHint: 'In der internationalen Form: + und 8 bis 15 Ziffern, etwa +44 7700 900123.',
        submit: 'Hinzufügen',
        done: (name) => `${name} hinzugefügt`,
        outcomes: { added: 'Hinzugefügt.' },
        already: (name) => `Stand schon auf der Liste, als ${name}.`,
    },

    removeRecipient: {
        title: (name) => `${name} von der Liste entfernen?`,
        text: (number, tenant) => `${number} bekommt keine SMS von ${tenant} mehr.`,
        done: (name) => `${name} entfernt`,
        outcomes: { removed: 'Entfernt.', not_listed: 'Stand nicht auf der Liste.' },
    },

    testSms: {
        title: (name) => `Probe-SMS an ${name} senden?`,
        text: (number, tenant) =>
            `${number} bekommt eine SMS, die sagt, dass die Alarme von ${tenant} diese Nummer erreichen. Sie zählt zur Grenze der Stunde.`,
        submit: 'Senden',
        done: (name) => `Die Probe-SMS an ${name} ist unterwegs`,
        result: 'Was daraus geworden ist',
        outcomes: {
            queued: 'Die Probe-SMS ist unterwegs.',
            limit: 'Nicht gesendet: Dieser Hammer hat in der letzten Stunde zu viele SMS gesendet.',
            not_listed: 'Nicht gesendet: Diese Nummer steht nicht mehr auf der Liste.',
        },
    },
};
