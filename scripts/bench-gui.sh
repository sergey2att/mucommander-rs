#!/usr/bin/env bash
# Замер GUI-каркаса (этап 11.1): холодный старт до первого кадра, RSS в покое,
# размер релизного бинаря `mc-gui`.
#
# Методика:
#   - старт: метка `first frame elapsed_ms=N` из tracing (stderr) — от начала
#     `main()` до первого прохода UI (включает создание окна и wgpu-контекста);
#     один прогревающий запуск, затем RUNS запусков, медиана;
#   - RSS в покое: `ps -o rss= -p <pid>` того же процесса через 5 с после
#     метки первого кадра, КиБ → МиБ, медиана;
#   - размер: `wc -c target/release/mc-gui`.
#
# Запуск: scripts/bench-gui.sh [RUNS]
set -euo pipefail
export LC_ALL=C
cd "$(dirname "$0")/.."

RUNS="${1:-5}"
RSS_WAIT="${RSS_WAIT:-5}"
BIN="${CARGO_TARGET_DIR:-target}/release/mc-gui"

log() { echo "[bench-gui] $*" >&2; }

cargo build --release -p mc-gui --bin mc-gui >/dev/null
[[ -x "$BIN" ]] || {
    echo "error: нет бинаря $BIN" >&2
    exit 1
}
SIZE_BYTES="$(wc -c < "$BIN" | tr -d ' ')"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# Один запуск: печатает "<startup_ms>\t<rss_kib>".
run_once() {
    local err="$1" pid ms rss
    "$BIN" >/dev/null 2>"$err" &
    pid=$!
    for _ in $(seq 1 2000); do
        if grep -q "first frame" "$err" 2>/dev/null; then
            break
        fi
        sleep 0.005
    done
    ms="$(sed -n 's/.*elapsed_ms=\([0-9.]*\).*/\1/p' "$err" | head -n 1)"
    if [[ -z "$ms" ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
        echo "error: нет метки first frame в $err" >&2
        return 1
    fi
    sleep "$RSS_WAIT"
    rss="$(ps -o rss= -p "$pid" 2>/dev/null | tr -d ' ')"
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    printf '%s\t%s\n' "$ms" "${rss:-0}"
}

log "warmup ..."
run_once "$tmp/warmup.err" >/dev/null

RESULTS="$tmp/results.tsv"
: > "$RESULTS"
for i in $(seq 1 "$RUNS"); do
    out="$(run_once "$tmp/run-$i.err")"
    printf '%s\n' "$out" >> "$RESULTS"
    log "run $i: $out"
done

# Медиана числовой колонки (1 — старт, 2 — RSS).
median_col() {
    awk -v c="$1" '{ print $c }' "$RESULTS" | sort -n | awk '
        { a[NR] = $1 }
        END {
            if (NR % 2 == 1) printf "%.4f\n", a[(NR + 1) / 2];
            else printf "%.4f\n", (a[NR / 2] + a[NR / 2 + 1]) / 2;
        }'
}

MS="$(median_col 1)"
RSS_KIB="$(median_col 2)"
RSS_MIB="$(awk -v k="$RSS_KIB" 'BEGIN { printf "%.2f", k / 1024 }')"
SIZE_MIB="$(awk -v b="$SIZE_BYTES" 'BEGIN { printf "%.2f", b / 1048576 }')"

printf 'startup_ms=%s\nrss_kib=%s\nrss_mib=%s\nbinary_bytes=%s\nbinary_mib=%s\n' \
    "$MS" "$RSS_KIB" "$RSS_MIB" "$SIZE_BYTES" "$SIZE_MIB"
