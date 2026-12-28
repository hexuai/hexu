#!/usr/bin/env bash
set -euo pipefail
export LC_ALL=C

if [[ $# != 4 || ! ${1:-} =~ ^[a-z][a-z0-9_.]*=[1-9][0-9]*$ ]]; then
    echo "Usage: $0 CASE=SIZE BEFORE_TPUI AFTER_TPUI OUTPUT_DIR" >&2
    exit 2
fi

workload=$1
before=$(realpath -e -- "$2")
after=$(realpath -e -- "$3")
out=$4
period=${TPUI_PERF_PERIOD:-100003}
duration=${TPUI_PERF_TIMEOUT:-90}
if [[ ! -f $before || ! -x $before || ! -f $after || ! -x $after ]]; then
    echo "Both tpui paths must be executable files built with --features bench." >&2
    exit 2
fi
if [[ ! $period =~ ^[1-9][0-9]*$ || ! $duration =~ ^[1-9][0-9]*$ ]]; then
    echo "TPUI_PERF_PERIOD and TPUI_PERF_TIMEOUT must be positive integers." >&2
    exit 2
fi
for tool in perf timeout jq stackcollapse-perf.pl difffolded.pl flamegraph.pl; do
    if ! command -v "$tool" >/dev/null; then
        echo "Missing tool: $tool" >&2
        exit 1
    fi
done

scratch=$(mktemp -d /tmp/tpui-picker-profile.XXXXXXXX)
trap 'rm -rf -- "$scratch"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

record() {
    local label=$1 binary=$2 session operations
    session="$scratch/$label"
    mkdir -- "$session"
    mkfifo -- "$session/control" "$session/ack"

    if ! env XDG_CONFIG_HOME="$session/config" XDG_STATE_HOME="$session/state" \
        XDG_CACHE_HOME="$session/cache" XDG_DATA_HOME="$session/data" \
        TPUI_PERF_CTL="$session/control" TPUI_PERF_ACK="$session/ack" \
        timeout --kill-after=5s "$duration" \
        perf record --no-buildid-cache --delay=-1 \
        --control="fifo:$session/control,$session/ack" \
        -e instructions:u -c "$period" --call-graph dwarf,8192 -m 2048 \
        -o "$scratch/perf.data.$label" -- "$binary" --bench-scale "$workload" \
        >"$scratch/$label.json" 2>"$scratch/$label.log"; then
        cat -- "$scratch/$label.log" >&2
        echo "$label recording failed (time limit: ${duration}s)." >&2
        return 1
    fi

    if ! operations=$(jq -er --arg case "${workload%=*}" --argjson size "${workload#*=}" \
        'select(.profile == "optimized")
         | .steps
         | select(length == 1 and .[0].case == $case and .[0].n == $size)
         | .[0] | .ops * .samples | select(. > 0)' "$scratch/$label.json"); then
        echo "$label did not report a single optimized benchmark for $workload." >&2
        return 1
    fi

    perf script -i "$scratch/perf.data.$label" | stackcollapse-perf.pl \
        >"$scratch/$label.folded"
    if [[ ! -s $scratch/$label.folded ]]; then
        echo "$label produced no stacks. Use a larger case size or lower TPUI_PERF_PERIOD." >&2
        return 1
    fi

    # The benchmark can choose different sample counts for the same workload.
    awk -v period="$period" -v ops="$operations" '{
        count = $NF
        sub(/ [0-9]+$/, "")
        printf "%s %.6f\n", $0, count * period / ops
    }' "$scratch/$label.folded" >"$scratch/$label-per-op.folded"
    flamegraph.pl --title "$workload $label" --subtitle "perf instructions:u, period $period, DWARF" \
        --countname "estimated instructions/op" "$scratch/$label-per-op.folded" \
        >"$scratch/$label.svg"
}

record before "$before"
record after "$after"
difffolded.pl "$scratch/before-per-op.folded" "$scratch/after-per-op.folded" >"$scratch/diff.folded"
flamegraph.pl --title "$workload after vs before" \
    --subtitle "After widths, red increases, blue decreases" \
    --countname "estimated instructions/op" "$scratch/diff.folded" >"$scratch/diff.svg"

{
    printf 'Workload: %s\nEvent: instructions:u\nPeriod: %s\nUnwinding: DWARF, 8192 bytes\n' "$workload" "$period"
    perf version
    uname -srmo
    sha256sum -- "$before" "$after"
} >"$scratch/profile.txt"

mkdir -p -- "$out"
mv -- "$scratch"/{before,after}.{json,log,folded,svg} "$scratch"/{before,after}-per-op.folded \
    "$scratch"/diff.{folded,svg} "$scratch"/perf.data.{before,after} "$scratch/profile.txt" "$out/"
