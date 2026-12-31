#!/usr/bin/env bash
# Runs everything for development on this machine: the Hammers of two pretended tenants and the console in front of
# them. Nobody signs in, a file takes the place of the storage and another one that of the resources in Azure. The
# console serves the web app when that was built (`pnpm build` in `ts/`); `pnpm dev` there brings one that follows
# changes.
#
# "north" tells people by SMS and "south" does not, so the console shows both. No SMS is sent: every message is a
# line in `.run/sms-north.jsonl`.
#
#   dev/server.sh            the Hammers "north" and "south" on ports 8081 and 8082, the console on 8080
#   ONLY=north dev/server.sh the console with only one of its two Hammers running, to see what it shows of the other
set -euo pipefail
cd "$(dirname "$0")"

RUN_DIR="${RUN_DIR:-$PWD/.run}"
CONSOLE_PORT="${CONSOLE_PORT:-8080}"
mkdir -p "$RUN_DIR"

(cd ../rs && cargo build --locked)
hammer="$PWD/../rs/target/debug/hammer"

pids=()
trap 'kill "${pids[@]}" 2>/dev/null || true' EXIT

# The Hammer of one tenant: its name, its port, and what it is called in an SMS if it tells people.
start_hammer() {
    local name="$1" port="$2" alert_name="${3:-}"
    local resources="$RUN_DIR/resources-$name.json"
    [[ -f "$resources" ]] || cp resources.json "$resources"
    local alerts=()
    if [[ -n "$alert_name" ]]; then
        # the limit of the hour is far away, so that the tests of the web app can run again and again
        alerts=(ALERT_SMS=file "ALERT_SMS_FILE=$RUN_DIR/sms-$name.jsonl" "ALERT_NAME=$alert_name"
            ALERT_MAX_PER_HOUR=200)
    fi
    env "${alerts[@]}" \
        MODE=tenant SIGN_IN=open LISTEN="127.0.0.1:$port" \
        STORE="$RUN_DIR/state-$name.json" ARM_FILE="$resources" \
        LIST_ACCESS=open \
        OWN_SUBSCRIPTION=00000000-0000-0000-0000-000000000009 \
        EXCLUDED_SUBSCRIPTIONS=00000000-0000-0000-0000-000000000003 \
        PROTECTED_IPS="${PROTECTED_IPS:-198.18.0.0/24 2001:2:0:a00::/56}" \
        GUARDED_IPS="${GUARDED_IPS:-198.18.1.0/24 2001:2:0:b00::/56}" \
        WORK_INTERVAL="${WORK_INTERVAL:-2}" \
        "$hammer" &
    pids+=("$!")
}

[[ "${ONLY:-north}" == north ]] && start_hammer north 8081 North
[[ "${ONLY:-south}" == south ]] && start_hammer south 8082

export MODE=console SIGN_IN=open LISTEN="127.0.0.1:$CONSOLE_PORT"
export HAMMERS='[
    {"name": "north", "label": "Tenant North", "url": "http://127.0.0.1:8081/mcp"},
    {"name": "south", "label": "Tenant South", "url": "http://127.0.0.1:8082/mcp"}
]'
if [[ -d ../ts/dist ]]; then
    export WEB_DIR="$PWD/../ts/dist"
fi
"$hammer" &
pids+=("$!")
wait -n
