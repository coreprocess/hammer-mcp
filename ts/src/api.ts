// The way to the Hammers of the tenants: what they take, what they answer, and how a call fails. The console server
// passes each call on with the token of the person; it knows the Hammers, the browser knows only their names.

import * as v from 'valibot';

// What the servers answer is checked before the pages use it: a Hammer of another version, or something in
// between that answers in its place, is told apart from an answer.

const hammer = v.object({ name: v.string(), label: v.string(), scope: v.string() });
/** The Hammer of one tenant. */
export type Hammer = v.InferOutput<typeof hammer>;

const signInConfig = v.object({ authority: v.string(), tenant_id: v.string(), client_id: v.string() });
export type SignInConfig = v.InferOutput<typeof signInConfig>;

/** `sign_in` is nothing on a server for development, where nobody signs in. */
const config = v.object({ version: v.string(), sign_in: v.nullable(signInConfig), hammers: v.array(hammer) });
export type Config = v.InferOutput<typeof config>;

// Lists of values (kinds, phases, outcomes, the reasons of refusals) are open: a console serves Hammers of several
// versions, and a later one may name a value this page has no words for. Such an answer still says what was done,
// so these values are read as text. The types name the values this page knows; `named` (language/named.ts) shows
// the others as they came.
const oneOfMany = v.string();
export type CallerKind = 'person' | 'application';
const who = v.object({ name: v.string(), kind: oneOfMany });
export type Who = v.InferOutput<typeof who>;

const paged = <Entry extends v.GenericSchema>(entry: Entry) =>
    v.object({ entries: v.array(entry), total: v.number(), page: v.number(), pages: v.number() });
export type Paged<T> = { entries: T[]; total: number; page: number; pages: number };
export type Paging = { page?: number; page_size?: number };

export type BanRefusal = 'no_address' | 'not_public' | 'protected' | 'guarded' | 'list_full';

const ban = v.object({
    ip: v.string(),
    reason: v.string(),
    by: who,
    banned_at: v.string(),
    until: v.string(),
    /** The address is guarded and was banned expressly. */
    guarded: v.boolean(),
    /** Why the gateway does not get this ban although it is in effect. */
    not_in_list: v.optional(oneOfMany),
    /** Only bans that have ended have the rest. `end` is `expired` or `unbanned`. */
    ended_at: v.optional(v.string()),
    end: v.optional(oneOfMany),
    unbanned_by: v.optional(who),
    unban_reason: v.optional(v.string()),
});
export type Ban = v.InferOutput<typeof ban>;

const banList = v.object({ ...paged(ban).entries, capacity: v.number() });
export type BanList = v.InferOutput<typeof banList>;

const banned = v.object({
    banned: v.array(v.string()),
    /** These stay banned as they were: their ban lasts longer. */
    kept: v.array(v.object({ ip: v.string(), until: v.string() })),
    refused: v.array(v.object({ ip: v.string(), code: oneOfMany })),
});
export type Banned = v.InferOutput<typeof banned>;

const unbanned = v.object({ unbanned: v.array(v.string()), not_banned: v.array(v.string()) });
export type Unbanned = v.InferOutput<typeof unbanned>;

export type ResourceKind = 'container_app' | 'function_app' | 'web_app' | 'cluster' | 'job';

const target = v.object({ id: v.string(), name: v.string(), kind: oneOfMany });
export type Target = v.InferOutput<typeof target>;

const targetGroup = v.object({
    /** The ID of the subscription. */
    id: v.string(),
    name: v.string(),
    /** By the kind of the resources. */
    counts: v.record(oneOfMany, v.number()),
    /** How many more there are that Hammer cannot stop because of the characters in their IDs. */
    skipped: v.number(),
    /** Only when the subscription was asked for. */
    resources: v.optional(v.array(target)),
});
export type TargetGroup = v.InferOutput<typeof targetGroup>;

/** `skipped` names the first of what Hammer cannot stop because of its ID. */
const targets = v.object({ subscriptions: v.array(targetGroup), skipped: v.array(v.string()) });
export type Targets = v.InferOutput<typeof targets>;

export type StopRefusal = 'invalid' | 'own_subscription' | 'excluded_subscription' | 'not_found';

/** Whether the people on the list of a Hammer are told by SMS, or why not. */
export type Queueing = 'queued' | 'limit' | 'no_recipients';

const stopResult = v.object({
    /** `again`: Hammer had stopped it before, and it did not stay so. */
    accepted: v.array(v.object({ ...target.entries, subscription: v.string(), again: v.boolean() })),
    already: v.array(v.string()),
    /** Hammer stopped these before and cannot see now whether they stand; it stops them once it sees them running. */
    unseen: v.array(v.string()),
    refused: v.array(v.object({ target: v.string(), code: oneOfMany })),
    /** What is in the subscriptions of the call and is not stopped, because of its ID. */
    skipped: v.array(v.string()),
    /** Only at a Hammer that tells people by SMS, and only when something was accepted. */
    sms: v.optional(oneOfMany),
});
export type StopResult = v.InferOutput<typeof stopResult>;

const startResult = v.object({
    accepted: v.array(v.string()),
    already: v.array(v.string()),
    cancelled: v.array(v.string()),
    not_stopped: v.array(v.string()),
    /** Only at a Hammer that tells people by SMS, and only when the call changed something. */
    sms: v.optional(oneOfMany),
});
export type StartResult = v.InferOutput<typeof startResult>;

export type Phase = 'pending' | 'stopping' | 'stopped' | 'starting';
export type Azure = 'running' | 'stopped' | 'changing' | 'draining' | 'unknown';
export type Outcome = 'started' | 'not_running' | 'cancelled' | 'gone' | 'excluded';
const order = v.object({ by: who, reason: v.string(), at: v.string() });
export type Order = v.InferOutput<typeof order>;

/** Something Hammer stopped or is about to, or, with an outcome, something that is past. */
const stopped = v.object({
    id: v.string(),
    name: v.string(),
    kind: oneOfMany,
    subscription_id: v.string(),
    subscription: v.string(),
    stop: order,
    stopped_at: v.optional(v.string()),
    start: v.optional(order),
    /** Who asked to stop it again while nobody could see whether it still stands. */
    stop_again: v.optional(order),
    phase: v.optional(oneOfMany),
    /** What Azure said at the last look. */
    azure: v.optional(oneOfMany),
    seen_at: v.optional(v.string()),
    /** Hammer stopped it, and somebody else started it again. */
    runs_again: v.optional(v.boolean()),
    /** A cluster is not started before. */
    starts_not_before: v.optional(v.string()),
    error: v.optional(v.string()),
    ended_at: v.optional(v.string()),
    outcome: v.optional(oneOfMany),
});
export type Stopped = v.InferOutput<typeof stopped>;

/** `error` says why the Hammer cannot look at Azure at the moment. */
const stoppedList = v.object({ ...paged(stopped).entries, error: v.optional(v.string()) });
export type StoppedList = v.InferOutput<typeof stoppedList>;

/** How far the messages of one occasion got. `pending` ones wait to be sent, `sent` ones the provider took. */
const tally = v.object({
    sms: oneOfMany,
    recipients: v.number(),
    pending: v.number(),
    sent: v.number(),
    delivered: v.number(),
    failed: v.number(),
});
export type Tally = v.InferOutput<typeof tally>;

/** An alert that is open, or, with an end, one that is over. */
const alert = v.object({
    key: v.string(),
    /** What the people on the list got. */
    text: v.string(),
    reason: v.string(),
    by: who,
    opened_at: v.string(),
    /** Nothing when the Hammer does not keep the messages any more. */
    sms: v.optional(tally),
    ended_at: v.optional(v.string()),
    ended_by: v.optional(who),
    end_reason: v.optional(v.string()),
    end_sms: v.optional(tally),
});
export type Alert = v.InferOutput<typeof alert>;

/** `recipients` says how many people are on the list now. */
const alertList = v.object({ ...paged(alert).entries, recipients: v.number() });
export type AlertList = v.InferOutput<typeof alertList>;

export type AlertOutcome = 'opened' | 'already_open';
export type EndOutcome = 'ended' | 'not_open';
/** `sms` and `recipients` only when the list was to be told: not for the end of an alert nobody was told about. */
const alerted = v.object({
    key: v.string(),
    outcome: oneOfMany,
    sms: v.optional(oneOfMany),
    recipients: v.optional(v.number()),
});
export type Alerted = v.InferOutput<typeof alerted>;

export type NoticeKind = 'stop' | 'start' | 'alert' | 'alert_ended' | 'stuck' | 'unseen' | 'runs_again' | 'test';
export type Stage = 'queued' | 'sent' | 'delivered' | 'failed';
export type Why = 'refused' | 'undelivered' | 'no_answer' | 'late' | 'removed';

const recipient = v.object({
    id: v.number(),
    name: v.string(),
    number: v.string(),
    added_by: who,
    added_at: v.string(),
    /** The last message to this number: what it was about and how far it got. `code` is the provider's. */
    last: v.optional(
        v.object({
            kind: oneOfMany,
            at: v.string(),
            stage: oneOfMany,
            why: v.optional(oneOfMany),
            code: v.optional(v.number()),
        })
    ),
});
export type Recipient = v.InferOutput<typeof recipient>;

const recipientList = v.object({ recipients: v.array(recipient), capacity: v.number() });
export type RecipientList = v.InferOutput<typeof recipientList>;

export type AddOutcome = 'added' | 'already';
export type RemoveOutcome = 'removed' | 'not_listed';
export type TestOutcome = 'queued' | 'limit' | 'not_listed';
/** `name` is the one the number is listed under: another one than the call gave when it was on the list already. */
const added = v.object({ outcome: oneOfMany, id: v.number(), name: v.string() });
export type Added = v.InferOutput<typeof added>;
const removed = v.object({ outcome: oneOfMany });
export type Removed = v.InferOutput<typeof removed>;
const tested = v.object({ outcome: oneOfMany });

/** A call a Hammer or the console refused or could not carry out; the message is in English. */
export class ApiError extends Error {
    readonly status: number;

    constructor(status: number, message: string) {
        super(message);
        this.name = 'ApiError';
        this.status = status;
    }
}

/** A request that got no answer. */
export class UnreachableError extends Error {}

/** No call can be sent to this Hammer before the person signs in again. */
export class SignInEndedError extends Error {
    /** What the sign-in is missing. */
    readonly scope: string | undefined;

    constructor(scope?: string) {
        super('The sign-in has ended.');
        this.scope = scope;
    }
}

/** Whether the person has to sign in again: the browser has no sign-in left, or the Hammer refuses it. */
export function isSignInEnded(error: unknown): boolean {
    return error instanceof SignInEndedError || (error instanceof ApiError && error.status === 401);
}

/** What the console answers for a tool a Hammer does not have. */
const NO_SUCH_TOOL = 501;

/** Whether the Hammer does not have the tool: it is of an earlier version, or it has no alerts. */
export function isToolMissing(error: unknown): boolean {
    return error instanceof ApiError && error.status === NO_SUCH_TOOL;
}

/** Whether asking again cannot help. */
export function isFinalError(error: unknown): boolean {
    const isRefused = error instanceof ApiError && error.status < 500 && error.status !== 429;
    return isRefused || isToolMissing(error) || error instanceof SignInEndedError;
}

type TokenSource = (scope: string) => Promise<string | undefined>;
let accessToken: TokenSource = async () => undefined;

/** Names where the token for each Hammer comes from, as soon as someone signed in. */
export function setTokenSource(source: TokenSource) {
    accessToken = source;
}

const refusal = v.object({ error: v.object({ message: v.pipe(v.string(), v.nonEmpty()) }) });

function messageOf(body: unknown): string | undefined {
    const parsed = v.safeParse(refusal, body);
    return parsed.success ? parsed.output.error.message : undefined;
}

/** The status of an answer that is none: what a gateway says about a server behind it. */
const NOT_UNDERSTOOD = 502;

async function send<Answer extends v.GenericSchema>(
    path: string,
    schema: Answer,
    token?: string,
    body?: object
): Promise<v.InferOutput<Answer>> {
    const headers = new Headers();
    if (token !== undefined) {
        headers.set('Authorization', `Bearer ${token}`);
    }
    if (body !== undefined) {
        headers.set('Content-Type', 'application/json');
    }
    let response: Response;
    try {
        const method = body === undefined ? 'GET' : 'POST';
        response = await fetch(path, { method, headers, body: body && JSON.stringify(body) });
    } catch (error) {
        throw new UnreachableError('The server cannot be reached.', { cause: error });
    }
    // a proxy in between may answer with something else than JSON
    const answer: unknown = await response.json().catch(() => undefined);
    if (!response.ok || answer === undefined) {
        throw new ApiError(response.status, messageOf(answer) ?? `The server answered with ${response.status}.`);
    }
    const parsed = v.safeParse(schema, answer);
    if (!parsed.success) {
        throw new ApiError(NOT_UNDERSTOOD, 'The server answered something this page does not understand.');
    }
    return parsed.output;
}

/** Calls a tool of a Hammer as the person who signed in. */
async function call<Answer extends v.GenericSchema>(hammer: Hammer, tool: string, schema: Answer, input: object) {
    const token = await accessToken(hammer.scope);
    return send(`/api/hammers/${hammer.name}/tools/${tool}`, schema, token, input);
}

export type BanWish = { ips: string[]; hours: number; reason: string; allow_guarded?: boolean };
export type BanFilter = Paging & { search: string; ended: boolean };
export type StopWish = { subscriptions?: string[]; resources?: string[]; reason: string };
export type StartWish = { all?: boolean; subscriptions?: string[]; resources?: string[]; reason: string };
export type AlertWish = { key: string; text: string; reason: string };

export const api = {
    config: () => send('/config.json', config),
    bans: (hammer: Hammer, filter: BanFilter) => call(hammer, 'list_bans', banList, filter),
    ban: (hammer: Hammer, wish: BanWish) => call(hammer, 'ban_ips', banned, wish),
    unban: (hammer: Hammer, ips: string[], reason: string) => call(hammer, 'unban_ips', unbanned, { ips, reason }),
    targets: (hammer: Hammer, subscription?: string) =>
        call(hammer, 'list_targets', targets, subscription === undefined ? {} : { subscription }),
    stop: (hammer: Hammer, wish: StopWish) => call(hammer, 'stop', stopResult, wish),
    stopped: (hammer: Hammer, ended: boolean, paging: Paging) =>
        call(hammer, 'list_stopped', stoppedList, { ended, ...paging }),
    start: (hammer: Hammer, wish: StartWish) => call(hammer, 'start', startResult, wish),
    alerts: (hammer: Hammer, ended: boolean, paging: Paging) =>
        call(hammer, 'list_alerts', alertList, { ended, ...paging }),
    alert: (hammer: Hammer, wish: AlertWish) => call(hammer, 'alert', alerted, wish),
    endAlert: (hammer: Hammer, key: string, reason: string) => call(hammer, 'end_alert', alerted, { key, reason }),
    recipients: (hammer: Hammer) => call(hammer, 'list_recipients', recipientList, {}),
    addRecipient: (hammer: Hammer, name: string, number: string) =>
        call(hammer, 'add_recipient', added, { name, number }),
    removeRecipient: (hammer: Hammer, number: string) => call(hammer, 'remove_recipient', removed, { number }),
    testRecipient: (hammer: Hammer, number: string) => call(hammer, 'test_recipient', tested, { number }),
};
