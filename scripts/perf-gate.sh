#!/usr/bin/env bash
# Perf-gate (этап 0.4): старт бинаря, размер бинаря, RSS, criterion-бенчи,
# порог регрессии против baseline.
#
# Требования: cargo, hyperfine >= 2.0 (cargo install hyperfine --locked), awk, sed.
#
# Что делает:
#   1) собирает release-бинарь `mc` (крейт mc-cli);
#   2) меряет старт `mc --version` (hyperfine, медиана 200 запусков), размер
#      бинаря, пиковую RSS (`mc ls --stats` по пустому каталогу, медиана 5 запусков);
#   3) гоняет criterion-бенчи (`cargo bench --workspace`) и берёт median из
#      target/criterion/**/new/estimates.json;
#   4) считает число уникальных normal-зависимостей (`cargo tree`): CLI (`mc-cli`)
#      и GUI (`mc-gui`) — раздельные бюджеты deps_max/gui_deps_max;
#   5) сравнивает с docs/perf/baseline.tsv (регрессия > regression_pct) и
#      бюджетами из docs/perf/BUDGETS.md (блок perf-gate:start..end);
#   6) пишет отчёт docs/perf/report.md; выходит ненулевым кодом при провале.
#
# Использование:
#   scripts/perf-gate.sh                    # проверка против baseline
#   scripts/perf-gate.sh --update-baseline  # перезаписать baseline (бюджеты проверяются)

set -euo pipefail
export LC_ALL=C

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

BASELINE="docs/perf/baseline.tsv"
REPORT="docs/perf/report.md"
BUDGETS="docs/perf/BUDGETS.md"
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
WORK="$TARGET_DIR/perf-gate"
UPDATE_BASELINE=0

for arg in "$@"; do
    case "$arg" in
        --update-baseline) UPDATE_BASELINE=1 ;;
        -h|--help)
            sed -n '2,22p' "$0"
            exit 0
            ;;
        *)
            echo "error: unknown argument: $arg" >&2
            exit 2
            ;;
    esac
done

log() { echo "[perf-gate] $*" >&2; }

die() {
    echo "error: $*" >&2
    exit 1
}

if ! command -v cargo >/dev/null 2>&1; then
    die "cargo не найден"
fi
if ! command -v hyperfine >/dev/null 2>&1; then
    die "hyperfine не найден (установите: cargo install hyperfine --locked)"
fi
HF_MAJOR="$(hyperfine --version | awk '{print $2}' | cut -d. -f1)"
if [[ "${HF_MAJOR:-0}" -lt 2 ]]; then
    die "нужен hyperfine >= 2.0 (JSON schema v2), найден: $(hyperfine --version)"
fi

read_threshold() {
    local key="$1" value
    value="$(sed -n '/perf-gate:start/,/perf-gate:end/p' "$BUDGETS" | sed -n "s/^${key}=//p" | head -n 1)"
    [[ -n "$value" ]] || die "порог '$key' не найден в $BUDGETS (блок perf-gate)"
    printf '%s\n' "$value"
}

REGRESSION_PCT="$(read_threshold regression_pct)"
STARTUP_MAX_MS="$(read_threshold startup_ms_max)"
RSS_MAX_MIB="$(read_threshold rss_mib_max)"
BINARY_MAX_BYTES="$(read_threshold binary_bytes_max)"
DEPS_MAX="$(read_threshold deps_max)"
GUI_DEPS_MAX="$(read_threshold gui_deps_max)"
RSS_MAX_KIB="$(awk -v mib="$RSS_MAX_MIB" 'BEGIN { printf "%d", mib * 1024 }')"

mkdir -p "$WORK/empty"
BIN="$TARGET_DIR/release/mc"

log "build release binary ($BIN) ..."
cargo build --release --bin mc >/dev/null

if [[ ! -x "$BIN" ]]; then
    die "release-бинарь не найден: $BIN"
fi

BINARY_BYTES="$(wc -c < "$BIN" | tr -d ' ')"

log "measure startup (hyperfine --warmup 20 --runs 200, shell=none) ..."
hyperfine --warmup 20 --runs 200 --shell=none \
    --export-json "$WORK/startup.json" "./$BIN --version" >/dev/null 2>&1
STARTUP_MS="$(awk '
    /^      "summary": \{/ { summary = 1 }
    summary && /^        "time_wall_clock": \{/ { wall = 1 }
    wall && /"median":/ {
        value = $2
        gsub(/[^0-9.eE+-]/, "", value)
        printf "%.4f\n", value * 1000
        exit
    }' "$WORK/startup.json")"
[[ -n "$STARTUP_MS" ]] || die "не удалось разобрать median из $WORK/startup.json"

log "measure peak RSS (mc ls --stats on empty dir, median of 5) ..."
RSS_SAMPLES=()
for _ in 1 2 3 4 5; do
    sample="$("./$BIN" ls --stats "$WORK/empty" | sed -n 's/^peak_rss_kib=//p')"
    [[ -n "$sample" ]] || die "mc ls --stats не вывел peak_rss_kib"
    RSS_SAMPLES+=("$sample")
done
RSS_KIB="$(printf '%s\n' "${RSS_SAMPLES[@]}" | sort -n | sed -n '3p')"

log "run criterion benches (cargo bench --workspace) ..."
BENCH_STAMP="$WORK/bench-stamp"
touch "$BENCH_STAMP"
if ! cargo bench --workspace > "$WORK/bench.log" 2>&1; then
    tail -n 40 "$WORK/bench.log" >&2
    die "cargo bench завершился с ошибкой"
fi

BENCH_KEYS=()
BENCH_VALUES=()
while IFS= read -r file; do
    id="${file#"$TARGET_DIR/criterion/"}"
    id="${id%/new/estimates.json}"
    id="${id//\//_}"
    value="$(sed -n 's/.*"median":{"confidence_interval":{[^}]*},"point_estimate":\([0-9.eE+-]*\).*/\1/p' "$file" | head -n 1)"
    [[ -n "$value" ]] || die "не удалось извлечь median из $file"
    BENCH_KEYS+=("bench_${id}_ns")
    BENCH_VALUES+=("$value")
done < <(find "$TARGET_DIR/criterion" -path '*/new/estimates.json' -newer "$BENCH_STAMP" 2>/dev/null | sort)
[[ ${#BENCH_KEYS[@]} -gt 0 ]] || die "criterion не создал ни одного new/estimates.json"

log "count normal dependencies (cargo tree: mc-cli, mc-gui) ..."
count_normal_deps() {
    cargo tree -p "$1" -e normal --prefix none \
        | sed 's/ (\*)$//' \
        | grep -v '^[[:space:]]*$' \
        | sort -u \
        | wc -l | tr -d ' '
}
DEPS_CRATES="$(count_normal_deps mc-cli)"
DEPS_GUI_CRATES="$(count_normal_deps mc-gui)"

CURRENT="$WORK/current.tsv"
{
    printf 'startup_ms\t%s\n' "$STARTUP_MS"
    printf 'binary_size_bytes\t%s\n' "$BINARY_BYTES"
    printf 'rss_kib\t%s\n' "$RSS_KIB"
    printf 'deps_crates\t%s\n' "$DEPS_CRATES"
    printf 'deps_gui_crates\t%s\n' "$DEPS_GUI_CRATES"
    i=0
    while [[ $i -lt ${#BENCH_KEYS[@]} ]]; do
        printf '%s\t%s\n' "${BENCH_KEYS[$i]}" "${BENCH_VALUES[$i]}"
        i=$((i + 1))
    done
} > "$CURRENT"

ROWS="$WORK/rows.md"
FAILED="$WORK/failed.txt"
: > "$ROWS"
: > "$FAILED"
FAILURES=0

baseline_value() {
    local key="$1"
    [[ -f "$BASELINE" ]] || return 0
    awk -F '\t' -v k="$key" '$1 == k { print $2; exit }' "$BASELINE"
}

evaluate_metric() {
    # $1=key $2=label $3=current $4=max ("" = нет абсолютного бюджета)
    # $5=regression (1/0) $6=budget text $7=precision $8=suffix
    local key="$1" label="$2" cur="$3" max="$4" regression="$5"
    local budget="$6" precision="$7" suffix="$8"
    local base="" cur_fmt base_fmt change="—" status="ok" message=""

    base="$(baseline_value "$key")"
    if [[ -z "$base" && "$UPDATE_BASELINE" -eq 0 ]]; then
        die "в $BASELINE нет ключа '$key' (запустите scripts/perf-gate.sh --update-baseline)"
    fi

    cur_fmt="$(awk -v v="$cur" -v p="$precision" -v s="$suffix" \
        'BEGIN { printf "%.*f%s", p, v, s }')"
    if [[ -n "$base" ]]; then
        base_fmt="$(awk -v v="$base" -v p="$precision" -v s="$suffix" \
            'BEGIN { printf "%.*f%s", p, v, s }')"
        change="$(awk -v c="$cur" -v b="$base" \
            'BEGIN { if (b == 0) { print "n/a" } else { printf "%+.2f%%", (c - b) / b * 100 } }')"
    else
        base_fmt="—"
    fi

    if [[ "$regression" -eq 1 && "$UPDATE_BASELINE" -eq 0 \
        && $(awk -v c="$cur" -v b="$base" -v p="$REGRESSION_PCT" \
            'BEGIN { print (c > b * (1 + p / 100)) ? 1 : 0 }') -eq 1 ]]; then
        status="FAIL"
        message="регрессия > ${REGRESSION_PCT}%"
    fi
    if [[ -n "$max" ]] && [[ $(awk -v c="$cur" -v m="$max" \
        'BEGIN { print (c > m) ? 1 : 0 }') -eq 1 ]]; then
        status="FAIL"
        message="${message:+$message; }бюджет ${budget}"
    fi

    printf '| %s | %s | %s | %s | %s | %s |\n' \
        "$label" "$cur_fmt" "$base_fmt" "$change" "$budget" "$status" >> "$ROWS"
    if [[ "$status" != ok ]]; then
        FAILURES=$((FAILURES + 1))
        printf '%s: %s\n' "$label" "$message" >> "$FAILED"
    fi
}

evaluate_metric startup_ms "Старт до завершения (\`mc --version\`)" "$STARTUP_MS" \
    "$STARTUP_MAX_MS" 1 "≤ ${STARTUP_MAX_MS} ms" 4 " ms"
evaluate_metric binary_size_bytes "Размер release-бинаря" "$BINARY_BYTES" \
    "$BINARY_MAX_BYTES" 1 "≤ $((BINARY_MAX_BYTES / 1024 / 1024)) MiB" 0 " B"
evaluate_metric rss_kib "Пиковая RSS (\`mc ls --stats\`)" "$RSS_KIB" \
    "$RSS_MAX_KIB" 1 "≤ ${RSS_MAX_MIB} MiB" 0 " KiB"
evaluate_metric deps_crates "Normal-зависимости CLI (\`mc-cli\`)" "$DEPS_CRATES" \
    "$DEPS_MAX" 0 "≤ ${DEPS_MAX}" 0 ""
evaluate_metric deps_gui_crates "Normal-зависимости GUI (\`mc-gui\`)" "$DEPS_GUI_CRATES" \
    "$GUI_DEPS_MAX" 0 "≤ ${GUI_DEPS_MAX}" 0 ""

i=0
while [[ $i -lt ${#BENCH_KEYS[@]} ]]; do
    key="${BENCH_KEYS[$i]}"
    label="${key#bench_}"
    label="${label%_ns}"
    evaluate_metric "$key" "Бенч \`${label}\`" "${BENCH_VALUES[$i]}" "" 1 \
        "регрессия ≤ ${REGRESSION_PCT}%" 2 " ns"
    i=$((i + 1))
done

if [[ "$UPDATE_BASELINE" -eq 1 && "$FAILURES" -eq 0 ]]; then
    {
        echo "# Perf-gate baseline; обновлён $(date -u +%Y-%m-%dT%H:%M:%SZ)"
        echo "# Команда: scripts/perf-gate.sh --update-baseline"
        cat "$CURRENT"
    } > "$BASELINE"
    log "baseline обновлён: $BASELINE"
fi

RESULT="PASS"
if [[ "$FAILURES" -gt 0 ]]; then
    RESULT="FAIL"
fi

CPU_INFO="$(sysctl -n machdep.cpu.brand_string 2>/dev/null || uname -m)"
GIT_REV="$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
if [[ -n "$(git status --porcelain 2>/dev/null || true)" ]]; then
    GIT_REV="${GIT_REV}-dirty"
fi
HOST_INFO="$(uname -srm)"

{
    echo "# Perf-gate report"
    echo
    echo "Сгенерирован: $(date -u +%Y-%m-%dT%H:%M:%SZ) командой \`scripts/perf-gate.sh\`."
    echo
    echo "- Машина: ${HOST_INFO}, CPU: ${CPU_INFO}"
    echo "- Git: \`${GIT_REV}\`"
    echo "- Baseline: \`${BASELINE}\`, пороги: \`${BUDGETS}\`"
    echo "- Порог регрессии против baseline: ${REGRESSION_PCT}% (старт, размер, RSS, бенчи)"
    echo
    echo "| Метрика | Текущее | Базовая | Изменение | Бюджет | Статус |"
    echo "|---|---:|---:|---:|---:|---|"
    cat "$ROWS"
    echo
    if [[ "$RESULT" = "PASS" ]]; then
        echo "Результат: **PASS**."
    else
        echo "Результат: **FAIL** (${FAILURES} метрик(и))."
        echo
        echo '```text'
        cat "$FAILED"
        echo '```' 
    fi
} > "$REPORT"

log "отчёт: $REPORT"
if [[ "$RESULT" != "PASS" ]]; then
    cat "$FAILED" >&2
    exit 1
fi
log "PASS"
