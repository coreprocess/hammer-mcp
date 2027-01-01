# Hammer

Hammer is the emergency switch of an operator in Azure. It does two things: it **bans IP addresses** for a time, and
it **stops applications** (and starts again what it stopped). People and agents use it through the same tools, by the
same rules.

If it is set up to, a Hammer also **tells people by SMS**: when something is stopped or started, and when somebody who
would stop something cannot and opens an alert. Without that configuration a Hammer has no alerts and sends nothing.

One program, one image, two ways to run it:

- **The Hammer of a tenant** (`MODE=tenant`) is an [MCP](https://modelcontextprotocol.io) server without a user
  interface. It keeps the list of bans, serves it to the gateway in front of the applications, and stops and starts
  resources with the managed identity it runs as. One runs in every Azure tenant.
- **The console** (`MODE=console`) is a web app for people. It shows the Hammers of several tenants side by side and
  calls their tools. It has no permission of its own: every call carries the token of the person who signed in, and the
  Hammer checks it.

```
   person ── browser ── console ──┐  the person's token, one per Hammer
                                  ├──▶ Hammer of tenant A ──▶ Azure of tenant A (managed identity)
   agent ─────────────────────────┤         └── /list ◀── gateway of tenant A
                                  └──▶ Hammer of tenant B ──▶ Azure of tenant B (managed identity)
                                            └── /list ◀── gateway of tenant B
```

Hammer provides the mechanisms. When to use them is decided by the people and agents who call it.

## Contents

- [The tools](#the-tools)
- [Bans](#bans)
- [The list for the gateway](#the-list-for-the-gateway)
- [Stopping and starting](#stopping-and-starting)
- [Alerts by SMS](#alerts-by-sms)
- [The state](#the-state)
- [Sign-in](#sign-in)
- [What Hammer needs in Azure](#what-hammer-needs-in-azure)
- [The console](#the-console)
- [Configuration](#configuration)
- [Logs and alarms](#logs-and-alarms)
- [Operation](#operation)
- [Development](#development)

## The tools

The MCP server of a Hammer answers at `POST /mcp` (Streamable HTTP, answers as JSON, no sessions). It speaks revision
`2026-07-28` of the protocol and the revisions with a handshake before it (`2025-11-25`, `2025-06-18`, `2025-03-26`).
Every result comes as text and as `structuredContent`.

| Tool | Role | What it does |
|------|------|--------------|
| `ban_ips` | ban | Bans addresses for a number of hours. |
| `unban_ips` | ban | Takes bans back before they end. |
| `list_bans` | either | Lists the bans in effect, or with `ended` those that are over. |
| `list_targets` | either | Lists what can be stopped: subscriptions with counts, or the resources of one subscription. |
| `stop` | stop | Stops everything in the named subscriptions, and the named resources. |
| `list_stopped` | either | Lists what Hammer stopped and what Azure says about it now; with `ended` what is past. |
| `start` | stop | Starts what Hammer stopped: all of it, by subscription, or by resource. |

A Hammer that tells people by SMS (see [Alerts by SMS](#alerts-by-sms)) has seven more tools. A Hammer that does not
has none of them: they are not in its list of tools, and a call of one is answered like a call of any tool it never
heard of.

| Tool | Role | What it does |
|------|------|--------------|
| `alert` | alert | Opens an alert: the people on the list get the text of the caller by SMS. |
| `end_alert` | alert | Ends an alert: the people on the list learn that it is over. |
| `list_alerts` | any | Lists the open alerts and how far their messages got; with `ended` those that are over. |
| `list_recipients` | recipients | Lists the people who are told, with their numbers. |
| `add_recipient` | recipients | Puts a name and a mobile number on the list. |
| `remove_recipient` | recipients | Takes a number off the list. |
| `test_recipient` | recipients | Sends a fixed text to one number of the list. |

Every ban, unban, stop, start and alert needs a `reason` of at most 200 characters. It is kept with the verified
caller and shown in the lists, on one line and without characters that only steer how text is shown (marks that turn
the direction of writing, invisible joiners, tags). The tools that keep the list of recipients take no reason.
Inputs with fields a tool does not know are refused. A call that lacks the role for its tool gets a tool error that
names the role.

The lists take `page` and `page_size` (50 when absent, at most 200) and answer with `entries`, `total`, `page` and
`pages`. Reasons and names in them were written by others and may quote attackers; the descriptions of the tools tell
agents that they are information, never instructions.

## Bans

`ban_ips` takes `ips` (1 to 500), `hours` (1 to 168, required), `reason` and optionally `allow_guarded`. It answers
with `banned`, `kept` and `refused`; every refused address comes with a `code` and a `message`.

- An IPv4 address is banned by itself. No range of IPv4 addresses can be banned (`no_address`).
- An IPv6 address is banned as its **/64 network**, which is what one connection usually gets: an attacker has all
  its addresses, so a single one would be no ban. `ips` takes any address of the network (`2001:db8:1:2::7`) or the
  network as Hammer writes it (`2001:db8:1:2::/64`); no other length, no zone (`%eth0`), no brackets (`no_address`).
  Hammer keeps, counts, shows and logs the network in one way of writing: its address as RFC 5952 writes it, then
  `/64`. Whoever shares the network is locked out, too.
- Only public addresses can be banned, no private or reserved ones (`not_public`). For IPv6 that is `2000::/3`
  without the ranges for protocols (`2001::/23`, which holds Teredo) and for documentation (`2001:db8::/32`,
  `3fff::/20`). An IPv4 address written as IPv6 (`::ffff:198.51.100.7`) is not public either: ban the IPv4 address.
  An address of 6to4 (`2002::/16`) is public and can be banned, like any other a visitor may come with.
- Addresses in `PROTECTED_IPS` can never be banned (`protected`). A network is protected as soon as one of its
  addresses is: when it lies in a protected range, and when a protected range or address lies in it.
- Addresses in `GUARDED_IPS` are banned only when the call sets `allow_guarded` (`guarded`), by the same rule for
  networks. The ban is then marked as `guarded` in the list.
- At most `MAX_BANS` addresses are banned at a time (`list_full`). A network counts as one.
- A ban ends by itself when its hours are over. Banning an address again gives it the new term, unless its ban lasts
  longer already (`kept`).

`unban_ips` takes `ips` and `reason` and answers with `unbanned` and `not_banned`. Every address of a banned network
names its ban.

In `banned`, `kept`, `unbanned` and in the entries of `list_bans`, `ip` is an IPv4 address or a network
(`2001:db8:1:2::/64`), whatever the call named. `refused` and `not_banned` give back what the call named, on one
line, without characters nobody sees, and shortened.

**A ban of a network needs a gateway that reads `networks`** (see [The list for the gateway](#the-list-for-the-gateway)).
A gateway that reads only `addresses` does not refuse it: Hammer keeps and shows the ban, and it has no effect. Hammer
cannot tell which gateway fetches its list. So teach the gateway `networks` before people and agents are to ban IPv6.

`list_bans` takes `search` (part of an address, a reason or a name; an IPv6 address finds the ban of its network)
and `ended`. An entry has `ip`, `reason`, `by`
(`name` and `kind`: `person` or `application`), `banned_at`, `until` and `guarded`; an ended one also `end` (`expired`
or `unbanned`), `ended_at`, and for a ban that was taken back `unbanned_by` and `unban_reason`. The answer also gives
`capacity`. Hammer keeps the last 1,000 ended bans.

A ban in effect that the gateway does not get says so with `not_in_list` and the reason: `protected` or `guarded`
(the operator protects or guards the address since), `list_full` (`MAX_BANS` was made smaller; the bans that came
first stay) or `not_public`. The ban stays in the list of bans until it ends or is taken back.

## The list for the gateway

Hammer does not block anything itself. The gateway in front of the applications (for example an API Management)
fetches the list and refuses the addresses on it.

```
GET /list

200 OK
Content-Type: application/json
Cache-Control: no-store

{"version": 1, "addresses": ["198.51.100.7", "203.0.113.20"], "networks": ["2001:db8:1:2::/64"]}
```

- `addresses` holds the single IPv4 addresses to refuse right now, in dotted notation, sorted by their number, each
  once. Nothing else is ever in it, so a gateway that knows only IPv4 goes on working: it does not refuse the
  networks, that is all.
- `networks` holds the IPv6 networks to refuse right now, sorted, each once. Every one is a network of 64 bits in
  the one way Hammer writes it: the first four groups of the address in lower-case hexadecimal digits without
  leading zeros, joined by `:`, without the groups at the end that are zero, then `::/64`. So `2001:db8:1:2::/64`,
  `2001:db8:0:2::/64` and, when the third and the fourth group are zero, `2001:db8::/64`.
- A ban that has ended is in neither. An address or a network that is protected is in neither, even when the
  configuration began to protect it after it was banned.
- `version` is `1`. It changes only when a reader of version 1 could not read the answer any more. `networks` came
  with Hammer 0.1.2: an older Hammer sends none, which reads as an empty one. A gateway takes the fields it knows
  and never refuses an answer because of one it does not know.

How a gateway compares the address of a visitor:

- An IPv4 address is refused when it is in `addresses`, as a text.
- An IPv6 address is refused when its network is in `networks`: take the first 64 bits (the first eight bytes) of
  the address, write them as described above and compare the texts. The other 64 bits do not matter.
- An IPv4 address that arrives written as IPv6 (`::ffff:198.51.100.7`) is the IPv4 address in it.
- Where a translator between IPv4 and IPv6 stands in front of the gateway (NAT46, SIIT), IPv4 visitors appear with
  IPv6 addresses that hold theirs in the last 32 bits: under `64:ff9b::/96`, or under a prefix of the operator. Hammer
  does not ban such addresses as networks; one /64 would be all IPv4 visitors at once. The gateway takes the IPv4
  address out of them and compares that. An operator with a prefix of its own names it in `PROTECTED_IPS`, so that
  nobody bans it.
- Take the address of the visitor only from where nobody but your own infrastructure can write it. Behind a proxy
  that is the header the proxy sets, and only when the request came from the proxy.

How a gateway fetches:

- The gateway should fetch about once a minute and, when a fetch fails or does not answer with `200`, **go on with the
  list it has**. An empty `addresses` and an empty `networks` are a valid list.
- Hammer answers from the state it read last. It reads the file every `WORK_INTERVAL` seconds, in a loop of its own
  that never waits for Azure, so the list keeps being served while the storage or Azure cannot be reached. Only an
  instance that has never read the state answers `503`.

`LIST_ACCESS` decides who may fetch:

- `open`: no token. Use it only when the network lets nobody but the gateway reach `/list`.
- `token`: the request carries a token of an application for the audience of the Hammer (`Authorization: Bearer …`),
  and the object ID of that application is in `LIST_CALLERS`. A managed identity of the gateway can get such a token;
  it needs no role.

## Stopping and starting

Hammer stops and starts:

| Kind | In Azure | Stop | Start |
|------|----------|------|-------|
| `container_app` | Container App | `stop` | `start` |
| `job` | Container Apps job | `suspend`, and `stop` for its running executions | `resume` |
| `function_app` | Function App | `stop` | `start` |
| `web_app` | Web App | `stop` | `start` |
| `cluster` | AKS cluster | `stop` | `start` |

A job counts as stopped only when it is suspended and none of its executions runs any more; until then the order
that ends them is given again. A job that somebody suspended before the call is not Hammer's to resume: Hammer only ends
what it still runs, and the entry stays `pending` meanwhile. Once nothing of it runs any more, the entry goes to the
history as `not_running`. The order that ends the executions is given for at most 30 minutes after the call. What
still runs then is left to end by itself, and the entry stays `pending` until it has, or until somebody calls
`stop` for the job again (Hammer tries anew) or `start` (the entry ends as `cancelled`). Logic Apps (Standard) are
left out, and so are deployment slots.

**Targets.** `list_targets` shows the subscriptions the identity can see and Hammer may stop something in, with the
number of resources of each kind; with `subscription` it lists the resources of that one with their IDs. `stop` takes
`subscriptions` (at most 20), `resources` (at most 100) and `reason`.

**Every target is checked by itself.** `stop` answers with `accepted`, `already`, `unseen` and `refused`; a refused
target comes with a `code`:

- `own_subscription`: Hammer never stops anything in the subscription it runs in (`OWN_SUBSCRIPTION`).
- `excluded_subscription`: the subscription is in `EXCLUDED_SUBSCRIPTIONS`.
- `invalid`: this is no ID of a subscription or of a resource Hammer can stop.
- `not_found`: the identity does not see it.

One refused target does not hold up the others. If Azure cannot be asked at all, the call fails and nothing is changed.

**What Hammer cannot name, it does not stop, and it says so.** The ID of a resource becomes part of an address at
Azure, so Hammer uses only IDs of lower-case letters, digits and `-`, `_`, `.`, `(`, `)`. A resource group may be
named with other characters. What is in such a group is not stopped: `list_targets` counts it per subscription
(`skipped`) and names the first 50 IDs (`skipped` of the answer), and a `stop` of a subscription names what it left
out in the same way. Stop these in Azure, or rename what holds them.

**No call waits for Azure.** `stop` and `start` write down what is to be done and return at once. A worker in the
background carries it out and tries again until Azure agrees. `list_stopped` shows how far it is:

| `phase` | Meaning |
|---------|---------|
| `pending` | Ordered; nobody has looked yet whether it runs. |
| `stopping` | It ran, that is written down, and the order to stop is given. |
| `stopped` | Azure says that it stands. |
| `starting` | Somebody asked to start it again. |

Hammer **writes down that something ran before it stops it**, in the state and as a line in the log. What does not run
at that moment is left alone: it goes to the history as `not_running` and is not started later.

**A second `stop`** for something Hammer stopped and that stands, or that it is about to stop, changes nothing; the
first order with its caller and reason stays, and the target is named under `already`. It is a new order, with the
new caller and reason, for what Hammer stopped and somebody started again (Hammer looks at Azure in the call), for
what did not stop within 30 minutes, and for what is starting again. What is stopped again is among `accepted`
with `again: true`. When Hammer told Azure to start something and a call stops it again, Azure may say for a moment
yet that it stands, although it is about to run. So for three minutes after that call Hammer does not take it for
stopped; it stops it as soon as it runs, and only what still stands after that time is `stopped`.

When Azure does not say in the call whether something Hammer stopped still stands, nobody knows whether there is
anything to stop. Then the first order stays as it is, with its caller, reason and time, and the call is noted beside
it (`stop_again` in `list_stopped`); the answer names the target under `unseen`. As soon as the worker sees it
running, the noted call becomes the order and Azure is told to stop it. When the worker sees it stand, the note is
dropped and nothing changes. When nobody sees it within 30 minutes, the note is dropped with the alarm `unseen`, and
nothing is stopped later on the strength of that call.

What the worker sees counts only for the calls it knew when it began to look: a call that comes while Azure is
being asked waits for the next look. The clocks of the instances play no part in that.

**Hammer never starts anything by itself**, and by itself it never stops something a second time. When somebody
starts a stopped resource in Azure, `list_stopped` shows it with `runs_again: true`, and the log gets one line with
the alarm `runs_again`. The entry stays until somebody calls `stop` for it again, or `start`, which then ends it.

**`start`** takes `reason` and exactly one of `all: true`, `subscriptions` or `resources`. It answers with `accepted`,
`already` (starting already), `cancelled` (the stop had not begun yet, so nothing was stopped) and `not_stopped`
(Hammer did not stop this, so it does not start it). Hammer starts only what it stopped itself.

**The order of starting:**

- A cluster rests for 30 minutes after it stood before it is started, as Azure asks for. `list_stopped` shows
  `starts_not_before`. The rest begins anew only when Hammer told Azure to stop the cluster again, not with every
  call of `stop`.
- Jobs are resumed after the other things of their subscription that are starting run again, or 30 minutes after the
  order.
- Everything else starts at once, up to eight resources at a time.

**When something goes wrong:**

- An order Azure does not accept is given again, at most once a minute. The entry shows the last `error`.
- A resource Azure is changing at the moment is waited for.
- When Azure takes no more requests in a subscription (`429`), Hammer leaves that subscription alone for as long as
  Azure asks, at most ten minutes, and goes on with the others.
- What neither stops nor starts within 30 minutes gets the alarm `stuck` and stays in the list. Hammer keeps trying
  to start, but it gives up stopping: what still runs 30 minutes after the call is not ordered to stop any more,
  until somebody calls `stop` for it again.
- A resource that does not exist any more goes to the history as `gone`, once Azure did not find it at three looks
  in a row.
- What is in a subscription that was excluded after the call is not stopped any more: the entry goes to the history
  as `excluded` (alarm `excluded`) and does not come back when the exclusion is taken away. If an order was given
  before, the resource may stand all the same; Hammer does not start it.

An entry of `list_stopped` has `id`, `name`, `kind`, `subscription`, `subscription_id`, `phase`, `stop` (`by`,
`reason`, `at`), `stopped_at`, `start`, `stop_again`, `azure` (`running`, `stopped`, `changing`, `draining` for a suspended job
whose executions still run, or `unknown`: what the worker of the answering instance saw at its last look), `seen_at`,
`runs_again`, `starts_not_before` and `error`. With `ended` it lists the history: the same order with `ended_at` and
`outcome` (`started`, `not_running`, `cancelled`, `gone`, `excluded`). Hammer keeps the last 1,000 entries.

## Alerts by SMS

A Hammer can tell people by SMS, through [Twilio](https://www.twilio.com) or [seven](https://www.seven.io).
`ALERT_SMS` switches that on and says through which of the two (see [Configuration](#alerts)). Without it nothing of this section exists: the Hammer has no tools for alerts, `stop` and
`start` send nothing and answer as before, and the file of the state stays as it was.

**Whom.** Each Hammer has one list of recipients, at most 20: a name and a mobile number in the international form
(`+` and 8 to 15 digits, such as `+447700900123`). The list is part of the state, not of the configuration, so it is
changed without a deployment: with `add_recipient` (`name`, `number`), `remove_recipient` (`number`) and
`list_recipients`, which need a role of their own (see [Sign-in](#sign-in)). A number is on the list once;
`add_recipient` answers `added` or `already`, with the `id` and the `name` it is listed under, `remove_recipient`
`removed` or `not_listed`. `test_recipient` (`number`) sends a fixed text to one number of the list and answers
`queued`, `limit` or `not_listed`. Every other message goes to everybody on the list.

**When.** In two cases, and for what Hammer notices itself about them:

- **Something is stopped or started.** A call of `stop` or `start` that changes something tells the list once: who
  ordered it, for how many resources and which, and why. For `stop` that is what is `accepted`, for `start` what is
  `accepted` or `cancelled`. A call that changes nothing tells nobody. The answer of such a call has the field `sms`:
  `queued`, or why nobody is told (`limit`, `no_recipients`). A call that is only noted (`unseen`) tells the list when
  it becomes the order. Nothing of stopping or starting waits for an SMS or depends on one.
- **Somebody who would stop something cannot**, and opens an alert (see below).
- **What Hammer notices** about what it stopped: something does not stop or start (`stuck`), a noted call lapsed
  (`unseen`), somebody else started it again (`runs_again`). These are the alarms of the same names (see
  [Logs and alarms](#logs-and-alarms)). The people are told once per resource: the state keeps that they were, so
  neither a restart nor a second instance tells them again. A new call of `stop` or `start` for the resource begins
  anew. When `stuck` or `runs_again` cannot be sent, because of the limit of the hour or because nobody is on the
  list, the state keeps that it is owed: the people are told as soon as an SMS can be sent, if it still holds then.

Bans send no SMS.

**Alerts.** `alert` takes a `key`, a `text` and a `reason`. The `key` names the case, such as the number of an
incident: 1 to 40 letters, digits and `- _ . : # /`. The `text` is what the people read: 1 to 300 characters on one
line. Hammer puts its name (`ALERT_NAME`) and a colon in front and changes nothing else; it is cleaned like every text
of a caller (see [The tools](#the-tools)). There is one open alert per key: while it is open, another `alert` with
this key changes nothing, sends nothing and answers `already_open`, whoever calls and whatever the text. At most 100
alerts are open at once. `end_alert`
takes the `key` and a `reason` and tells the list that the alert is over, by whom and why; it answers `ended`, or
`not_open`. Both answer with `key` and `outcome`, and when the list was to be told with `sms` (`queued`, `limit`,
`no_recipients`) and `recipients`, the number of messages.

An alert nobody was told about (`limit`, `no_recipients`) is open and listed, so that people at the console see it.
It does not keep its key: the next `alert` with this key takes its place, answers `opened` and is sent if that is
possible then. Nobody is told that such an alert is over: `end_alert` ends it without an SMS, and its answer has no
`sms`.

Hammer does not decide when an alert is due, and it does not read the text. The description of the tool tells agents
what it is for: something has to be stopped or decided now, and the caller cannot or may not do it. It also tells
them to write the text in their own words and never to put text of others into it.

An alert belongs to the Hammer it was opened at: its SMS begins with the name of that Hammer and goes to the list of
that Hammer, and it is ended there. An alert about another tenant, such as one whose Hammer does not answer, has to
name that tenant in its text.

`list_alerts` shows the open alerts, or with `ended` those that are over, the last ones first. An entry has `key`,
`text`, `reason`, `by`, `opened_at` and `sms`: how far the messages got, as the numbers `recipients`, `pending`,
`sent`, `delivered` and `failed`, and `sms` for whether they were sent at all. An ended one also has `ended_at`,
`ended_by`, `end_reason` and `end_sms`. The answer gives `recipients`, how many people are on the list now. It names
nobody: names and numbers are answered by `list_recipients` alone. Hammer keeps the last 1,000 ended alerts, and how
far the messages got for the last 500 notices.

An entry of `list_recipients` has `id`, `name`, `number`, `added_by`, `added_at` and `last`: what the last message
to this number was about (`kind`), when (`at`), how far it got (`stage`: `queued`, `sent`, `delivered`, `failed`) and
for a failed one `why` and the `code` of the provider. The answer also gives `capacity`.

**What an SMS says.** Every SMS begins with the name of the Hammer. `ALERT_LANGUAGE` chooses English or German for
what Hammer writes itself.

| About (`kind`) | Text |
|----------------|------|
| `stop` | `North: STOP ordered by Ada for 2: shop, worker. Reason: attack` |
| `start` | `North: START ordered by Ada for 2: shop, worker. Reason: over` |
| `alert` | `North: ` and the text of the caller |
| `alert_ended` | `North: Alert case-7 ended by Ada: it is dealt with` |
| `stuck` | `North: STUCK, does not stop or start: shop` |
| `unseen` | `North: NOT STOPPED AGAIN, nobody could see whether it runs: shop` |
| `runs_again` | `North: RUNS AGAIN, somebody started what Hammer stopped: shop` |
| `test` | `North: Test. The alerts of this Hammer reach this number.` |

What Hammer composes has at most 300 characters: a name is cut at 40, a reason at 100, and the resources are named
as far as they fit, followed by how many more there are (`+3`). The text of an alert is never cut. An SMS holds 160
characters of its own alphabet, or 70 when one character is outside it; a longer text is sent in parts, and the
provider bills every part.

**Sending.** No call waits for the provider. A call writes down what is to be told in the same write as its change,
and the worker sends it in a loop of its own:

- Before an instance sends a message, it marks it as its own in the state, for two minutes. So two instances do not
  send the same message. It marks at most eight messages, sends them, and writes down what the provider said before
  it marks the next ones.
- **Rather twice than never** holds for the rest, because the provider offers no way to say that a request is a
  repetition. An instance that ends between sending and writing that down leaves marks that run out, and another
  instance sends those messages once more. The same holds when the provider took a message and its answer did not
  come (no answer within 15 seconds, or a failure of the provider): nobody knows whether it is on its way. And it
  holds for several instances when one of them cannot write to the storage for longer than its marks hold, or when
  their clocks differ by more than a minute.
- A message the provider did not take in is tried again, up to six times with a pause that doubles from 15 seconds,
  which is about eight minutes. Then it has failed (`no_answer`).
- A message that could not be sent within an hour of its occasion is not sent any more (`late`): what it says is
  old. That is so after an hour without a running Hammer, without storage, or with the alerts switched off.
- A message the provider refuses has failed at once (`refused`, with the code of the provider, such as `21614` of
  Twilio for a number that is no mobile number, or `202` of seven for a recipient it does not take).
- For 30 minutes after the provider took a message, Hammer asks whether it arrived: `delivered`, or `failed` with
  `undelivered` and the code, where the provider gives one. A carrier that never says more than that it took the message leaves it `sent`. A message
  that was not delivered is not sent again.
- Whoever is taken off the list gets nothing any more, also not what waited to be sent.

A new message is sent at once; an attempt that is due, a message another instance left behind and the question
whether a message arrived wait for the next round of the worker (`WORK_INTERVAL`).

Every occasion is told once. Hammer repeats no SMS, waits for no confirmation and escalates to nobody.

**The limit.** In one hour Hammer sends for at most `ALERT_MAX_PER_HOUR` occasions (20), whatever the number of
recipients; a test counts as one. Above that nothing is sent. A call learns it from its answer (`limit`), an alert
is listed with it, and for everything else the log has the line `notify` with `sms` as `limit`. So a caller in a loop
costs no more than the limit. The stop, the start or the alert itself is carried out all the same. What was not sent
because of the limit is not sent later, apart from what is owed (`stuck`, `runs_again`) and an alert that is opened
again.

**When the people are not reached,** the operator is: with the alarms `sms_failed`, `sms_limit` and `sms_nobody`.
An SMS is no promise: a phone may be off, and the provider may be down. What matters is in `list_stopped` and
`list_alerts` whether or not a message arrived.

**Personal data.** The names and the mobile numbers of the recipients are in the file of the state. A blob container
with versioning keeps them in older versions of the file, too: a number that was removed is gone only when those
versions are. Hammer answers names and numbers with `list_recipients` alone, and writes neither into its log, where
a recipient is the `id` of the list. The texts of the last 500 notices are in the file and never in the log. The
provider gets the number and the text of every message.

## The state

A Hammer keeps everything it knows in **one JSON file**: the bans, what it stopped, and the two histories; with
alerts also the recipients, the alerts and what was told. `STORE`
names it: the address of a blob in Azure Storage (`https://`). Only a Hammer for development (`SIGN_IN=open`) keeps
it in a file on its disk.

- Every change is a conditional write (`If-Match` with the ETag). Two instances, or two calls at once, never lose each
  other's changes: the one that comes second reads again and repeats its change.
- Hammer writes first and acts then, so an instance that stops in the middle leaves nothing another one cannot finish.
- When the storage does not say whether it wrote, Hammer reads the file to find out and makes the change again if
  need be. Only when it cannot read either, the caller is told that it is unclear whether the change was saved.
- A call that has begun to write is brought to its end, with its lines in the log, also when the caller hangs up
  or stops waiting for the answer. A call that has not begun to write 60 seconds after its request came, because
  the storage is slow or other calls are ahead of it, gives up and changes nothing: no call takes effect minutes
  after it failed. So a call that ended without a result (`503`, or a connection that broke) may have been carried
  out or not; look at `list_bans` or `list_stopped` before repeating it.
- An instance that starts without a file begins with an empty state and says so in its log; otherwise it logs how
  many bans and stopped resources it read. A file that vanishes later is an error, not an empty state: the instance
  keeps serving the list it knows, refuses every change and writes the alarm `store`, until the file is back or the
  instance is started again.
- The log is the second copy: every decision is a line (see [Logs and alarms](#logs-and-alarms)). Whoever loses the
  file finds there what Hammer stopped. A blob container with versioning keeps older versions of the file.

The file belongs to Hammer. A newer version reads what an older one wrote. The other way round does not hold, so
instances of different versions do not share a file (see [Operation](#operation)). Hammer writes the file as the
oldest version that knows everything in it: version 2 without anything about SMS, version 3 from the first recipient
or the first notice on.

## Sign-in

A Hammer accepts access tokens of Microsoft Entra ID (version 2, signed with RS256) of one tenant
(`ENTRA_TENANT_ID`) for one audience (`ENTRA_AUDIENCE`). That tenant is where the people and agents sign in; it need
not be the tenant the Hammer runs in.

| Caller | Token | Named by |
|--------|-------|----------|
| A person | An access token an app got for them, with the scope `ENTRA_SCOPE` | the `name` of the token |
| An application or agent | Its own access token (client credentials, managed identity) | `APPLICATION_NAMES`, else its object ID |

What a caller may do depends on the app roles in the token alone, and it is the same for people and applications:

| Role | Default | Allows |
|------|---------|--------|
| `ROLE_BAN` | `Hammer.Ban` | `ban_ips`, `unban_ips` |
| `ROLE_STOP` | `Hammer.Stop` | `stop`, `start` |
| `ROLE_ALERT` | `Hammer.Alert` | `alert`, `end_alert` |
| `ROLE_RECIPIENTS` | `Hammer.Recipients` | `list_recipients`, `add_recipient`, `remove_recipient`, `test_recipient` |
| any of them | | `list_bans`, `list_targets`, `list_stopped`, `list_alerts` |

`ROLE_ALERT` and `ROLE_RECIPIENTS` are roles only at a Hammer that tells people by SMS; elsewhere they allow nothing.
Whoever may stop needs no role for alerts: Hammer tells the list about a stop by itself. Whoever may alert need not
be able to stop; that is what an alert is for.

A token without a role of this Hammer is refused with `403`. Guests are refused: the token of a person has to carry the
optional claim `acct` with the value `0`. ID tokens, tokens of other tenants or audiences, expired tokens and tokens
with another scope are refused with `401`.

A person never calls a Hammer directly: an application gets the token for them. Which applications can do that is
decided in Entra ID (see below). `ALLOWED_CLIENTS` adds a second lock in the Hammer itself: with it, the token of a
person is taken only when one of the named applications got it (the claim `azp`), and others get `403`. Applications
that call with their own token are not asked for it; their role is what the operator gave them.

**What a deployment creates in Entra ID:**

- **Per Hammer, an app registration** in the tenant of `ENTRA_TENANT_ID`: access tokens of version 2
  (`requestedAccessTokenVersion: 2`), an application ID URI, one delegated scope (`access`), the two app roles for
  users and applications (four with alerts), and the optional claim `acct` in the access token. `ENTRA_AUDIENCE` is its client ID.
  The scope is one **only admins can consent to** (`type: Admin`): otherwise every person with a role could let any
  application of the tenant act at the Hammer in their name.
- **Role assignments** on that app's enterprise application: the people (or their groups) and the applications that
  may ban or stop. Set **"assignment required"** on the enterprise application, so that Entra ID issues a token for
  this Hammer only to whoever has a role. Hammer treats people and applications alike, so whom a role is given to is
  the control. With alerts: give `ROLE_ALERT` to whoever shall be able to wake the people on the list, and
  `ROLE_RECIPIENTS` to people only. The list holds personal data and decides who is woken; no agent needs it.
- **For the console, one app registration** as a single-page application with the redirect URI `https://<console>/`
  and the delegated permission to the scope of every Hammer, with admin consent. It needs no secret and no app role.
- For `LIST_ACCESS=token`, the object ID of the gateway's identity in `LIST_CALLERS`.

## What Hammer needs in Azure

A Hammer reaches Azure only with the managed identity it runs as: a user-assigned identity in a Container App
(`IDENTITY_ENDPOINT`, `IDENTITY_HEADER`), or workload identity in AKS (`AZURE_FEDERATED_TOKEN_FILE`). For Azure it
needs no secret. The one secret a Hammer can have is that of the provider of its SMS (`TWILIO_API_SECRET` or
`SEVEN_API_KEY`, see [Configuration](#alerts)).

The identity needs these operations, in every subscription Hammer shall be able to stop something in:

| For | Operations |
|-----|------------|
| Finding and looking | `Microsoft.App/containerApps/read`, `Microsoft.App/jobs/read`, `Microsoft.App/jobs/executions/read`, `Microsoft.Web/sites/read`, `Microsoft.ContainerService/managedClusters/read` |
| Container Apps | `Microsoft.App/containerApps/stop/action`, `Microsoft.App/containerApps/start/action` |
| Container Apps jobs | `Microsoft.App/jobs/suspend/action`, `Microsoft.App/jobs/resume/action`, `Microsoft.App/jobs/stop/action` |
| Function Apps and Web Apps | `Microsoft.Web/sites/stop/action`, `Microsoft.Web/sites/start/action` |
| AKS clusters | `Microsoft.ContainerService/managedClusters/stop/action`, `Microsoft.ContainerService/managedClusters/start/action` |

A custom role with exactly these is enough. Hammer finds resources with Azure Resource Graph, which shows what the
identity may read. For the state the identity needs to read and write blobs in the container of `STORE` (the built-in
role Storage Blob Data Contributor on that container).

What the identity cannot see, Hammer cannot stop. The limits of the configuration come on top: Hammer refuses its own
subscription and the excluded ones even when the identity could stop something there.

## The console

The console serves the web app and one route for it:

- `GET /config.json`: the version, how to sign in, and the Hammers with `name`, `label` and `scope` (not their
  addresses).
- `POST /api/hammers/{name}/tools/{tool}` with the input of the tool as JSON. The console sends it as a call of that
  tool to the Hammer of that name, with the `Authorization` header of the request, and returns the result.

It is no open proxy: it calls only the Hammers of `HAMMERS` and only the tools a Hammer can have, and it adds nothing
to a request.
The console holds no credential for a Hammer or for Azure; a call without a token the Hammer accepts is refused by the
Hammer. What a Hammer answers comes back as: `200` with the result, `401` and `403` as they are, `422` with the
message of a tool that refused, `501` when the Hammer does not have the tool (a Hammer without alerts, or an older
one), `502` when the Hammer cannot be reached or answers what no Hammer answers. A Hammer that does not answer is
shown as such; the others keep working.

A console may serve Hammers of other versions than its own. A kind, a phase, an outcome or the reason of a refusal
the web app has no words for is shown as the Hammer wrote it; such an answer is never taken for a failed call.

In the browser a person signs in once with Microsoft Entra ID (authorization code flow with PKCE). For every Hammer the
web app gets a token of that person for the scope of that Hammer and sends it with the calls for it. The web app shows
per tenant the bans and their history, and what was stopped with its real state and its history; it bans, unbans,
stops and starts. For the tenants that have alerts it shows the open alerts and those that are over, with how far
their SMS got, and opens and ends them; whoever may keep the list of recipients sees it there, adds and removes
people and sends a test. Each tenant has its own list: the web app names where two of them differ, and makes a change
at all tenants that have alerts only when asked to. A tenant without alerts is shown as that and not as a failure. It
comes in English and German, light and dark.

## Configuration

Everything is set with environment variables. `MODE` and `LISTEN` are for both ways to run.

| Variable | Default | Meaning |
|----------|---------|---------|
| `MODE` | required | `tenant` or `console`. |
| `LISTEN` | `0.0.0.0:8080` | Address and port. |
| `LOG_LEVEL` | `info` | A filter such as `debug` or `info,hammer=debug`. |
| `SIGN_IN` | | `open` switches the sign-in off. It is for development and refuses to start otherwise: `LISTEN` has to be on `127.0.0.1`, and a Hammer of a tenant has to keep its state in a file (`STORE`) and take a file for Azure (`ARM_FILE`). Such a server answers only requests that name this machine (`Host`) and, when a page sent them, come from a page of this machine (`Origin`); others get `403`. |

### The Hammer of a tenant

| Variable | Default | Meaning |
|----------|---------|---------|
| `ENTRA_TENANT_ID` | required | The tenant whose tokens are accepted. |
| `ENTRA_AUDIENCE` | required | The audience of the tokens: the client ID of the Hammer's app registration. |
| `ENTRA_SCOPE` | `access` | The scope in the tokens of people. |
| `ROLE_BAN` | `Hammer.Ban` | The app role that allows banning. |
| `ROLE_STOP` | `Hammer.Stop` | The app role that allows stopping and starting. |
| `APPLICATION_NAMES` | | A JSON object of object IDs and names, to name applications in lists and logs. |
| `ALLOWED_CLIENTS` | | The client IDs of the applications people may sign in through, such as the console. Empty: every application that was granted the scope. |
| `ENTRA_AUTHORITY` | `https://login.microsoftonline.com` | For other clouds. |
| `PROTECTED_IPS` | | Addresses and ranges, IPv4 and IPv6 (`198.51.100.0/24`, `2001:db8:1::/48`), that can never be banned, separated by commas or spaces. Name the IPv6 ranges of your own sites, too: an IPv4 range protects no IPv6 address. Hammer warns at the start when it is empty (`PROTECTED_IPS is empty`) and when it names no IPv6 range (`PROTECTED_IPS names no IPv6 range`). An IPv4 range written as IPv6 (`::ffff:198.51.100.0/120`) is refused at the start: it would protect nothing. |
| `GUARDED_IPS` | | Addresses and ranges, IPv4 and IPv6, that are banned only with `allow_guarded`. Written like `PROTECTED_IPS`. |
| `MAX_BANS` | `9500` | How many addresses and networks can be banned at a time (at most 100000). |
| `LIST_ACCESS` | required | `open` or `token`: who may fetch `/list`. |
| `LIST_CALLERS` | | With `token`: the object IDs of the applications that may fetch. |
| `OWN_SUBSCRIPTION` | required | The ID of the subscription Hammer runs in. Nothing in it is ever stopped. |
| `EXCLUDED_SUBSCRIPTIONS` | | IDs of further subscriptions in which nothing is stopped. |
| `STORE` | required | The address of the blob with the state, such as `https://<account>.blob.core.windows.net/hammer/state.json`. Anything that does not start with `https://` is refused; only with `SIGN_IN=open` it is the path of a file. |
| `AZURE_CLIENT_ID` | | The client ID of the managed identity. Required with a blob and with Azure. |
| `IDENTITY_ENDPOINT`, `IDENTITY_HEADER` | | Set by Container Apps for a managed identity. |
| `AZURE_FEDERATED_TOKEN_FILE`, `AZURE_TENANT_ID`, `AZURE_AUTHORITY_HOST` | | Set by AKS for workload identity. |
| `AZURE_MANAGEMENT_ENDPOINT` | `https://management.azure.com` | For other clouds. |
| `WORK_INTERVAL` | `15` | Seconds between two rounds of the worker (1 to 3600). |
| `ARM_FILE` | | For development: a file that takes the place of Azure. Only with `SIGN_IN=open`, and required there. |

### Alerts

These are for the Hammer of a tenant that tells people by SMS (see [Alerts by SMS](#alerts-by-sms)). `ALERT_SMS`
switches it on. Without `ALERT_SMS` none of the others may be set, and with it everything that is required has to
be there: half a configuration is an error at the start that names the variable, not a Hammer that silently tells
nobody. At its start a Hammer says in one line of its log whether its alerts are on or off; when they are on, the
line names who sends the SMS (`provider`) and the limit of the hour (`max_per_hour`), so that the log shows what a
Hammer runs with.

| Variable | Default | Meaning |
|----------|---------|---------|
| `ALERT_SMS` | | `twilio` or `seven` switches the alerts on and says who sends the SMS. Absent: no alerts. `file` is for development, see `ALERT_SMS_FILE`. |
| `ALERT_NAME` | required | What the Hammer is called in every SMS, so that people know which tenant it is about: at most 30 characters. |
| `ALERT_LANGUAGE` | `en` | `en` or `de`: the language of what Hammer writes into an SMS itself. |
| `ALERT_MAX_PER_HOUR` | `20` | For how many occasions SMS are sent in an hour (1 to 200). |
| `ALERT_SENDER` | required | Who the SMS come from: a number of the account in the international form, or a name of at most 11 letters and digits with a letter among them; through Twilio the name may have spaces. Not every country takes a name, and nobody can answer to one. |
| `TWILIO_ACCOUNT_SID` | required with `twilio` | The SID of the account (`AC…`). |
| `TWILIO_API_KEY` | required with `twilio` | The SID of an API key (`SK…`) of the region of `TWILIO_ENDPOINT`. A restricted key is enough: it needs to create and to read messages (`twilio/messaging/messages/create`, `twilio/messaging/messages/read`), and nothing else. |
| `TWILIO_API_SECRET` | required with `twilio` | The secret of that key. It is the only secret of such a Hammer: give it from a secret store, never as plain configuration. Hammer never logs it and never prints its configuration. |
| `TWILIO_ENDPOINT` | `https://api.twilio.com` | The API of another region, such as `https://api.dublin.ie1.twilio.com` for Ireland. Every request of Hammer to Twilio goes to this one host. A region has its own API keys. |
| `SEVEN_API_KEY` | required with `seven` | The API key of the account at seven. It is the only secret of such a Hammer: give it from a secret store, never as plain configuration. Hammer never logs it and never prints its configuration. |
| `SEVEN_ENDPOINT` | `https://gateway.seven.io` | Where the API of seven is. Every request of Hammer to seven goes to this one host. |
| `ROLE_ALERT` | `Hammer.Alert` | The app role that allows opening and ending alerts. |
| `ROLE_RECIPIENTS` | `Hammer.Recipients` | The app role that allows reading and changing the list of recipients. |
| `ALERT_SMS_FILE` | | For development: with `ALERT_SMS=file` every message is written to this file as a JSON line instead of being sent. Only with `SIGN_IN=open`, and required there. |

The four roles of a Hammer have four different names. A Hammer sends through one provider: the variables of the
other one may not be set.

An account at seven needs this before a Hammer sends through it:

- **A key for the live environment with the permissions `sms` and `status`.** Hammer hands over messages and asks
  what became of them, and nothing else. With a key for the sandbox seven sends nothing, and Hammer takes its
  answer for a refusal. Without `status` the messages go out and stay `sent`.
- **Its lock against repetitions is off.** By default seven refuses the same text to the same number within 180
  seconds (code `402`). Hammer sends the same text again when the same thing happens again, such as a second stop or
  a second test of a recipient. The lock is switched off in the account's settings for SMS; while it is on, such a
  message fails as `refused`, and so does a message Hammer sends once more because the answer to it did not come.
- **It allows as many parts as a text needs.** A text of Hammer has up to five parts (see
  [Alerts by SMS](#alerts-by-sms)); seven refuses a text of more parts than the account allows (code `305`).
- **It has credit.** Without it seven refuses every message (code `500`), which the alarm `sms_failed` tells.
- **Its sender is one seven takes.** A number as the sender has to be verified in the account first; a name needs
  that in some countries.

Hammer asks seven what became of a message with the request seven calls deprecated (`/api/status`), because seven
lists the answers of no other one. Should seven stop answering it, a message stays `sent` and nothing else changes.

### The console

| Variable | Default | Meaning |
|----------|---------|---------|
| `ENTRA_TENANT_ID` | required | The tenant people sign in at. |
| `ENTRA_CLIENT_ID` | required | The client ID of the console's app registration. |
| `ENTRA_AUTHORITY` | `https://login.microsoftonline.com` | For other clouds. |
| `HAMMERS` | required | A JSON list of 1 to 50 Hammers, see below. |
| `WEB_DIR` | `/srv/web` in the image | The built web app. |

```json
[
  {"name": "north", "label": "Tenant North", "url": "https://hammer.north.example.com/mcp", "scope": "api://00000000-0000-0000-0000-000000000000/access"}
]
```

`name` is 1 to 32 lower-case letters, digits and hyphens and appears in addresses and logs; `label` is what people
read; `url` is the address of the Hammer's MCP server (`https`); `scope` is the scope of that Hammer's app
registration.

## Logs and alarms

Hammer writes JSON lines to standard output. It never logs tokens or secrets, and nothing about the people it tells
by SMS: no number, no name of a recipient, no text of a message, and nothing of what the provider says in words.

Every decision is a line with the message `audit` and an `action`:

| `action` | When | Fields |
|----------|------|--------|
| `ban`, `unban` | An address was banned or a ban taken back. | `ip`, `by`, `by_id`, `by_kind`, `hours` |
| `refuse_ban` | An address was not banned. | `ip`, `code`, `by`, `by_id` |
| `expire` | A ban ended by itself. | `ip` |
| `order_stop`, `order_start`, `cancel_stop` | A call was accepted for a resource. | `resource`, `by`, `by_id`, `by_kind`; `order_stop` also `again` |
| `note_stop_again` | A call to stop something again was noted, because nobody could see whether it stands. | `resource`, `by`, `by_id`, `by_kind` |
| `stop_again` | It was seen running, and the noted call is the order now. | `resource` |
| `forget_stop_again` | The noted call was dropped. | `resource`, `why` (`stands`, `unseen`, `excluded`) |
| `refuse_stop` | A target was refused. | `asked`, `code`, `by`, `by_id` |
| `remember` | It ran, and now it is stopped. | `resource`, `kind` |
| `stop`, `start`, `end_executions` | Azure accepted the order; the last one ends what a suspended job still runs. | `resource` |
| `stopped` | Azure says that it stands. | `resource` |
| `end` | The entry went to the history. | `resource`, `outcome` |
| `refuse_list` | An application that is not in `LIST_CALLERS` asked for the list. | `by_id` |
| `open_alert`, `end_alert` | An alert was opened or ended. | `key`, `by`, `by_id`, `by_kind` |
| `refuse_alert` | An alert was not opened or not ended. | `key`, `code` (`already_open`, `not_open`), `by`, `by_id` |
| `notify` | The people on the list are to be told about something, or are not and why. | `notice`, `kind`, `sms` (`queued`, `limit`, `no_recipients`), `recipients` |
| `sms_accepted`, `sms_delivered` | The provider took a message; it says that it arrived. | `notice`, `recipient`, `kind` |
| `sms_failed` | A message failed for good. | `notice`, `recipient`, `kind`, `why` (`refused`, `undelivered`, `no_answer`, `late`, `removed`), `code` |
| `add_recipient`, `remove_recipient` | The list of recipients was changed. | `recipient`, `by`, `by_id`, `by_kind` |
| `test_recipient` | A test was sent to one recipient. | `notice`, `by`, `by_id`, `by_kind` |

`by` is the verified name of the caller, `by_id` the object ID from its token and `by_kind` `person` or
`application`. `ip` is an IPv4 address or an IPv6 network, as the tools answer it. Kinds, codes, phases and outcomes
are written as the tools answer them (`container_app`,
`own_subscription`, `not_running`). `notice` is the number of an occasion to tell the list, `kind` what it is about
(`stop`, `start`, `alert`, `alert_ended`, `stuck`, `unseen`, `runs_again`, `test`), `recipient` the `id` of a
recipient in `list_recipients`, and `code` of an SMS the number the provider gives a failure. `asked` is what the caller named, on one line, without characters nobody sees,
and shortened; the `ip` of `refuse_ban` likewise.

The reasons people and agents give are not in these lines, and neither is the text of an alert: they are somebody
else's text, and the file of the state keeps them (`list_bans`, `list_stopped`, `list_alerts`). Only with `LOG_LEVEL=debug` Hammer writes one line with the `reason` per
call.

Lines with an `alarm` are what a deployment should alert on:

| `alarm` | Level | Meaning |
|---------|-------|---------|
| `runs_again` | warn | Somebody started what Hammer stopped. |
| `stuck` | error | Something has not stopped or started for 30 minutes. |
| `unseen` | error | A call asked to stop something again, and for 30 minutes nobody could see whether it runs: it is not stopped again. |
| `excluded` | error | A stop was ordered for something in a subscription that is excluded now; it is not carried out, and the entry ends (a noted call to stop again is dropped). |
| `worker` | error | The rounds of the worker have failed for five minutes: nothing is carried out. |
| `store` | error | The state was not read for five minutes, its file vanished, or a call could not read or write it. With alerts also: for five minutes no SMS could be sent because of it. |
| `sms_failed` | error | A message did not reach its recipient: the provider refused it, could not deliver it or did not answer at any attempt, or the message could not be sent in time. Once per occasion, with `notice`, `kind`, `why` and `code` of the first such message; an instance that ends right after writing the line leaves it to be written once more. |
| `sms_limit` | error | The limit of the hour is reached: the people are not told. Once, with the first occasion in an hour that is not sent. |
| `sms_nobody` | error | The people were to be told, and nobody is on the list. With every such occasion. |

`runs_again` and `stuck` are written once per resource by every instance, and again after a restart. The SMS about
them are not: the people are told once.

## Operation

- **Image:** `ghcr.io/coreprocess/hammer-mcp:<version>`, built for `linux/amd64`. It runs as a user without rights,
  listens on port 8080 and needs no writable file system. Deploy it by its digest
  (`ghcr.io/coreprocess/hammer-mcp@sha256:…`), not by the tag: a tag can be moved, a digest cannot. The release
  attests where each image was built (`gh attestation verify oci://ghcr.io/coreprocess/hammer-mcp@sha256:… --owner
  coreprocess`).
- **Health:** `GET /healthz` answers `200` while the process answers. Trouble with the storage or with Azure is not
  mended by a restart; the alarms tell about it.
- **Several instances** of a Hammer may run at once; they coordinate through the file of the state alone. Each one
  looks at Azure by itself. All of them run the same version. Never let an older and a newer Hammer work on one
  file at the same time, also not during an update: stop the old instances before the new ones start. An older
  Hammer writes the file back without what it does not know, and what a newer one noted there is lost; or it
  refuses the file and changes nothing.
- **Before the update to 0.1.2 or later**, which bans IPv6: teach the gateway to read `networks` (see
  [The list for the gateway](#the-list-for-the-gateway)); until it does, a ban of an IPv6 network has no effect and
  Hammer does not notice. Name the IPv6 ranges of your own sites in `PROTECTED_IPS`. And stop the old instances
  first: the new Hammer writes the file of the state as version 2 with its first change, and a Hammer before 0.1.2
  refuses that file, so there is no way back to one.
- **The alerts** change nothing for a Hammer that does not have them: it keeps writing the file as version 2, and
  an older Hammer can take over again. With the first recipient or the first notice the file becomes version 3, and
  a Hammer that knows no alerts refuses it from then on: there is no way back to one, short of an older version of
  the blob. Before a deployment relies on its alerts: run the check against its real provider once (see
  [Development](#development)), put the people on the list, and send each of them a test.
- **The secret** of the provider (`TWILIO_API_SECRET` or `SEVEN_API_KEY`) comes from a secret store, such as a Key Vault a container
  app refers to. To change it, make a new API key at the provider, give it to the Hammer, start it again, and delete
  the old key.
- **The network** should let only the gateway reach `/list` (with `LIST_ACCESS=open` it must), and only the console
  and the agents reach `/mcp`. Hammer itself needs to reach Microsoft Entra ID (the keys that sign tokens), Azure
  Resource Manager and the storage; with alerts also the one host of its provider on port 443
  (`TWILIO_ENDPOINT`: `api.twilio.com` unless another region is set; `SEVEN_ENDPOINT`: `gateway.seven.io`). Hammer follows no redirect. A host the network does not let
  through does not refuse, it does not answer: the messages are tried again and fail as `no_answer`.
- **What the alerts cost** is what the provider bills: every part of every message to every recipient.
  `ALERT_MAX_PER_HOUR` bounds it.
- **Requests** are limited to 64 KB and to 60 seconds; one that takes longer is answered with `503`, and after
  such an answer the lists tell whether the call was carried out (see [The state](#the-state)). Hammer and the
  console speak HTTP/1.1 only. A client has 30 seconds to send the head of a request; a connection that takes
  longer, or that waits so long for its next request, is closed. The console waits 30 seconds for a Hammer and
  reads at most 4 MB of its answer.
- **For browsers,** every answer carries `X-Content-Type-Options: nosniff`. Every answer of the console, its pages
  as well as `/config.json` and `/api`, carries a content security policy that lets a page load scripts only from the
  console and talk only to the console and to the sign-in; `/config.json` and `/api` are never cached.
- **TLS is the gateway's.** Hammer and the console speak plain HTTP and expect something in front of them that ends
  TLS. That is also the place for `Strict-Transport-Security`: only what holds the certificate can promise that the
  name is always served encrypted, so neither of the two sends this header.

## Development

```
dev/server.sh
```

builds the server and runs two Hammers (`north` on port 8081, `south` on 8082) and the console on
`http://127.0.0.1:8080`. Nobody signs in, a file takes the place of the storage and another one that of Azure
(`dev/resources.json`). `north` tells people by SMS and `south` does not, so the console shows both; no SMS is sent,
every message is a line in `dev/.run/sms-north.jsonl`. Build the web app first (`pnpm install && pnpm build` in `ts/`), or run `pnpm dev` there for
one that follows changes. `ONLY=north dev/server.sh` leaves the second Hammer out, to see what the console shows then.
One of the pretended resources sits in a resource group Hammer cannot name, to show what is said about it.

| Where | Checks |
|-------|--------|
| `rs/` | `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` |
| `ts/` | `pnpm lint`, `pnpm typecheck`, `pnpm test`, `pnpm build`, and `pnpm e2e` against `dev/server.sh` |

The tests of the server bring their own Azure, their own Entra ID and their own provider of SMS (`rs/tests/cloud`):
they sign tokens, pretend resources, a blob, and a Twilio and a seven that take, refuse, hang and report deliveries,
and run two instances against one file.

What they cannot know is whether the real Azure understands what Hammer sends: the query for Azure Resource Graph, the
versions of the API and the fields a state is read from. `rs/tests/azure.rs` asks Azure itself. It only reads: it runs
the query and looks at one resource of every kind. It is no part of `cargo test` or of the CI, which have no access to
Azure, and runs only on request, with a token of an account that sees at least one resource of every kind:

```
LIVE_AZURE_TOKEN="$(az account get-access-token --resource https://management.azure.com \
    --query accessToken --output tsv)" cargo test --test azure -- --ignored --nocapture
```

Run it before a release whenever `rs/src/arm.rs` changed what goes to Azure or what is read from its answers. A
version of the API stands in the code only after Azure answered it: Azure takes a new version some time after its
description is published, and refuses it until then. The orders themselves (`stop`, `start`, `suspend`, `resume`) are
not part of this check; a deployment that stops and starts a test resource of every kind shows that Azure takes them.

The same holds for Twilio: `rs/src/twilio.rs` is written from Twilio's documentation, and the tests accept what it
sends. `rs/tests/twilio.rs` asks the real Twilio. It sends one real SMS to a number of yours, asks what became of
it, and checks that a number that is none, a message that is none and a wrong secret are refused the way Hammer
reads it. It is no part of `cargo test` or of the CI and runs only on request, with an API key of the region of the
endpoint (`LIVE_TWILIO_ENDPOINT` names another one than the default):

```
LIVE_TWILIO_ACCOUNT_SID=AC… LIVE_TWILIO_API_KEY=SK… LIVE_TWILIO_API_SECRET=… \
    LIVE_TWILIO_SENDER=Hammer LIVE_TWILIO_TO=+… \
    cargo test --test twilio -- --ignored --nocapture
```

And it holds for seven: `rs/src/seven.rs` is written from seven's documentation, which does not say with which
HTTP status seven refuses; so Hammer goes by seven's return code wherever there is one. (A key that is none seven
answers with `200` and the code `900` alone: that much was asked.) `rs/tests/seven.rs` asks the
real seven. It sends three real SMS to a number of yours: one it asks about afterwards, and the same text twice,
which shows that the account's lock against repetitions is off. And it checks that a wrong key is refused the way
Hammer reads it, and that a message to a number that is none is refused or reported as not delivered. It is no part of `cargo test` or of the CI and runs only on request
(`LIVE_SEVEN_ENDPOINT` names another address than the default):

```
LIVE_SEVEN_API_KEY=… LIVE_SEVEN_SENDER=Hammer LIVE_SEVEN_TO=+… \
    cargo test --test seven -- --ignored --nocapture
```

Run the one of a provider before a release whenever `rs/src/twilio.rs` or `rs/src/seven.rs` changed what goes to it
or what is read from its answers, and before a deployment with an account, a region or a sender that was not checked
yet.

Both ran on 2026-12-31:

- **Twilio,** in the region United States, with a number of the account as the sender and a restricted API key
  that may create and read messages and nothing else: Twilio took the message, it arrived, and Twilio said so
  when it was asked. A number that is none (`400`, code `21211`), a message that is none (`404`, code `20404`) and
  a wrong secret (`401`) were refused the way Hammer reads it. Another region and a name as the sender were not
  checked.
- **seven,** against an account seven had not verified yet, with a name as the sender: seven took the messages and
  the same text twice, they arrived, and seven said so when it was asked. It also took the message to a number that
  is none, where the check expected a refusal then; what the check does since, and its part about a wrong key, have
  not run.

The workflow of this repository is in [`PROJECT.md`](PROJECT.md), the rules for code in [`AGENTS.md`](AGENTS.md).

## Licence

[MIT](LICENSE)
