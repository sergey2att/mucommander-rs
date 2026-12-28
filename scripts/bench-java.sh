#!/usr/bin/env bash
# Базовые замеры Java-оригинала muCommander (этап 0.2).
#
# Требования: JDK 17+, git, curl/wget нет, python нет; сеть для первого gradle-билда
# (оригинал тянет зависимости с Maven Central / JitPack / JetBrains, см. README оригинала).
#
# Метрики:
#   startup_to_ui_ms  — от старта JVM до `muC UI presented after: N ms` (лог оригинала,
#                       линия логируется после WindowManager.createNewMainFrame -> setVisible).
#   rss_idle_mib      — RSS процесса через 5 с после появления UI.
#   list_ls_10k_ms    — `AbstractFile.ls()` для каталога с 10 000 файлов.
#   list_attrs_10k_ms — `ls()` + атрибуты каждого файла (isDirectory/isHidden/isSymlink/
#                       getSize/getDate/getPermissionsString) — то, что читает таблица файлов.
#   copy_file_ms      — `AbstractFile.copyTo()` файла 1 GiB (потоковое копирование 64 KiB).
#   zip_open_10k_ms   — `new ZipArchiveFile(...).getEntryIterator()` по всем 10 000 записям
#                       (разбор центрального каталога).
#
# Переменные окружения:
#   MUCOMMANDER_PROBE  путь к клону оригинала (по умолчанию /tmp/mucommander-probe)
#   BENCH_DIR          каталог фикстур/результатов (по умолчанию /tmp/mucommander-bench)
#   BENCH_RUNS         запусков для startup/RSS (по умолчанию 5)
#   BENCH_MICRO_RUNS   прогонов list/zip (по умолчанию 7)
#   BENCH_COPY_RUNS    прогонов copy (по умолчанию 3)
#   BENCH_IDLE_SECONDS ожидание перед замером RSS (по умолчанию 5)

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

PROBE="${MUCOMMANDER_PROBE:-/tmp/mucommander-probe}"
BENCH_DIR="${BENCH_DIR:-/tmp/mucommander-bench}"
RUNS="${BENCH_RUNS:-5}"
MICRO_RUNS="${BENCH_MICRO_RUNS:-7}"
COPY_RUNS="${BENCH_COPY_RUNS:-5}"
WARMUPS="${BENCH_WARMUPS:-2}"
COPY_WARMUPS="${BENCH_COPY_WARMUPS:-1}"
IDLE_SECONDS="${BENCH_IDLE_SECONDS:-5}"
LIST_FILES="${BENCH_LIST_FILES:-10000}"
ZIP_ENTRIES="${BENCH_ZIP_ENTRIES:-10000}"
COPY_MIB="${BENCH_COPY_MIB:-1024}"

if [[ -n "${JAVA_HOME:-}" && -x "$JAVA_HOME/bin/java" ]]; then
    JAVA="$JAVA_HOME/bin/java"
    JAVAC="$JAVA_HOME/bin/javac"
else
    JAVA="$(command -v java || true)"
    JAVAC="$(command -v javac || true)"
fi
if [[ -z "$JAVA" || -z "$JAVAC" ]]; then
    echo "error: JDK 17+ required (java/javac not found)" >&2
    exit 1
fi

log() { echo "[bench-java] $*" >&2; }

if [[ ! -d "$PROBE" ]]; then
    log "clone muCommander into $PROBE"
    git clone --depth 1 https://github.com/mucommander/mucommander "$PROBE" >&2
fi
PROBE="$(cd "$PROBE" && pwd)"
[[ -x "$PROBE/gradlew" ]] || { echo "error: $PROBE/gradlew not found" >&2; exit 1; }

ARGS_FILE="$PROBE/build/runJpms/args.txt"
JDK_ID="$("$JAVA" -version 2>&1 | head -n 1)"
JDK_MARKER="$PROBE/build/.bench-java-jdk"

# Оригинал компилирует module-info отдельной задачей в тот же каталог классов.
# При смене JDK Gradle перекомпилирует compileJava, и старый module-info.class ломает сборку.
if [[ -d "$PROBE/build" ]] && [[ ! -f "$JDK_MARKER" || "$(cat "$JDK_MARKER" 2>/dev/null || true)" != "$JDK_ID" ]]; then
    log "probe build state is from another JDK; running gradle clean ..."
    (cd "$PROBE" && ./gradlew --console=plain clean >&2)
fi

log "build Java original (runJpms -h) ..."
BUILD_OUT="$(cd "$PROBE" && ./gradlew --console=plain runJpms --args="-h" 2>&1)" || {
    echo "$BUILD_OUT" >&2
    exit 1
}
[[ -f "$ARGS_FILE" ]] || { echo "error: $ARGS_FILE was not generated" >&2; exit 1; }
mkdir -p "$PROBE/build"
printf '%s\n' "$JDK_ID" > "$JDK_MARKER"

TMP_INIT="$(mktemp "${TMPDIR:-/tmp}/mc-bench-init.XXXXXX.gradle")"
cleanup_init() { rm -f "$TMP_INIT"; }
trap cleanup_init EXIT
cat > "$TMP_INIT" <<'GRADLE'
allprojects {
    tasks.register('printRuntimeClasspath') {
        doLast {
            def cfg = configurations.findByName('runtimeClasspath')
            if (cfg != null) println("CLASSPATH=" + cfg.asPath)
        }
    }
}
GRADLE

CP_OUT="$(cd "$PROBE" && ./gradlew -q --console=plain --init-script "$TMP_INIT" \
    :mucommander-commons-util:jar :mucommander-commons-runtime:jar \
    :mucommander-commons-io:jar :mucommander-commons-file:jar \
    :mucommander-format-zip:jar :mucommander-format-zip:printRuntimeClasspath 2>&1)" || {
    echo "$CP_OUT" >&2
    exit 1
}
CP="$(printf '%s\n' "$CP_OUT" | sed -n 's/^CLASSPATH=//p' | tail -n 1)"
[[ -n "$CP" ]] || { echo "error: failed to resolve runtime classpath" >&2; exit 1; }
CP="$CP:$PROBE/mucommander-format-zip/build/classes/java/main"

mkdir -p "$BENCH_DIR/classes"
JAVA_BIN="$BENCH_DIR/classes"
"$JAVAC" -cp "$CP" -d "$JAVA_BIN" "$ROOT/scripts/bench-java/Bench.java"

BENCH_ERR="$BENCH_DIR/bench.err"
run_bench() {
    "$JAVA" -cp "$JAVA_BIN:$CP" Bench "$@" 2>"$BENCH_ERR" || {
        cat "$BENCH_ERR" >&2
        return 1
    }
}

metric_field() {
    # metric_field "<out>" <metric-name> <field-name>
    printf '%s\n' "$1" | LC_ALL=C awk -v n="$2" -v f="$3" '
        $1 == "METRIC" && $2 == n {
            for (i = 3; i <= NF; i++) {
                if (index($i, f "=") == 1) {
                    print substr($i, length(f) + 2)
                }
            }
        }'
}

median_of() {
    printf '%s\n' "$@" | sort -n | LC_ALL=C awk '
        { a[NR] = $1 }
        END {
            if (NR % 2 == 1) printf "%.0f\n", a[(NR + 1) / 2];
            else printf "%.1f\n", (a[NR / 2] + a[NR / 2 + 1]) / 2;
        }'
}

min_of() {
    printf '%s\n' "$@" | sort -n | head -n 1
}

max_of() {
    printf '%s\n' "$@" | sort -n | tail -n 1
}

log "prepare fixtures in $BENCH_DIR ..."
LIST_DIR="$BENCH_DIR/list-$LIST_FILES"
LIST_READY="$BENCH_DIR/.list-$LIST_FILES.ready"
if [[ ! -f "$LIST_READY" || "$(cat "$LIST_READY" 2>/dev/null || true)" != "$LIST_FILES" ]]; then
    run_bench gen-list "$LIST_DIR" "$LIST_FILES" >/dev/null
    printf '%s\n' "$LIST_FILES" > "$LIST_READY"
fi

ZIP_FILE="$BENCH_DIR/entries-$ZIP_ENTRIES.zip"
ZIP_READY="$BENCH_DIR/.zip-$ZIP_ENTRIES.ready"
if [[ ! -f "$ZIP_READY" || "$(cat "$ZIP_READY" 2>/dev/null || true)" != "$ZIP_ENTRIES" ]]; then
    run_bench gen-zip "$ZIP_FILE" "$ZIP_ENTRIES" >/dev/null
    printf '%s\n' "$ZIP_ENTRIES" > "$ZIP_READY"
fi

COPY_SRC="$BENCH_DIR/copy-$COPY_MIB-mib.bin"
COPY_DST="$BENCH_DIR/copy-$COPY_MIB-mib.dst"
COPY_BYTES=$((COPY_MIB * 1024 * 1024))
if [[ ! -f "$COPY_SRC" || "$(wc -c < "$COPY_SRC" | tr -d ' ')" != "$COPY_BYTES" ]]; then
    log "generate $COPY_MIB MiB random file ..."
    dd if=/dev/urandom of="$COPY_SRC" bs=1048576 count="$COPY_MIB" 2>/dev/null
fi

log "measure list/copy/zip ..."
LIST_OUT="$(run_bench list "$LIST_DIR" "$WARMUPS" "$MICRO_RUNS")"
COPY_OUT="$(run_bench copy "$COPY_SRC" "$COPY_DST" "$COPY_WARMUPS" "$COPY_RUNS")"
ZIP_OUT="$(run_bench zip "$ZIP_FILE" "$WARMUPS" "$MICRO_RUNS")"

# --- Замеры запуска GUI ---
PREFS_DIR="$BENCH_DIR/prefs"
EMPTY_DIR="$BENCH_DIR/empty"
mkdir -p "$PREFS_DIR" "$EMPTY_DIR"
rm -f "$PREFS_DIR/preferences.xml" "$PREFS_DIR/snapshot.xml"
cat > "$PREFS_DIR/preferences.xml" <<EOF
<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<preferences>
    <log>
        <level>INFO</level>
    </log>
    <theme>
        <path>Native</path>
        <type>predefined</type>
    </theme>
    <check_for_updates_on_startup>false</check_for_updates_on_startup>
    <startup_folder>
        <on_startup>customFolders</on_startup>
        <custom_folders>
            <left>$EMPTY_DIR</left>
            <right>$EMPTY_DIR</right>
        </custom_folders>
    </startup_folder>
</preferences>
EOF

START_LOG="$BENCH_DIR/startup.log"

launch_app() {
    : > "$START_LOG"
    "$JAVA" "@$ARGS_FILE" -p "$PREFS_DIR" > "$START_LOG" 2>&1 &
    APP_PID=$!
}

wait_ui_ms() {
    local app_pid="$1" i ms
    for ((i = 0; i < 600; i++)); do
        ms="$(sed -n 's/.*muC UI presented after: \([0-9][0-9]*\) ms.*/\1/p' "$START_LOG" | tail -n 1)"
        if [[ -n "$ms" ]]; then
            printf '%s\n' "$ms"
            return 0
        fi
        if ! kill -0 "$app_pid" 2>/dev/null; then
            return 1
        fi
        sleep 0.1
    done
    return 2
}

stop_app() {
    local app_pid="$1"
    kill -TERM "$app_pid" 2>/dev/null || true
    for _ in $(seq 1 50); do
        kill -0 "$app_pid" 2>/dev/null || break
        sleep 0.1
    done
    if kill -0 "$app_pid" 2>/dev/null; then
        kill -KILL "$app_pid" 2>/dev/null || true
    fi
    wait "$app_pid" 2>/dev/null || true
}

wait_or_die() {
    local app_pid="$1" ms status
    set +e
    ms="$(wait_ui_ms "$app_pid")"
    status=$?
    set -e
    if [[ $status -ne 0 ]]; then
        echo "error: muCommander did not present UI (status=$status)" >&2
        tail -n 40 "$START_LOG" >&2 || true
        stop_app "$app_pid"
        exit 1
    fi
    printf '%s\n' "$ms"
}

log "warm-up GUI launch ..."
launch_app
wait_or_die "$APP_PID" >/dev/null
sleep 1
stop_app "$APP_PID"

START_SAMPLES=()
RSS_SAMPLES=()
for ((run = 1; run <= RUNS; run++)); do
    launch_app
    ms="$(wait_or_die "$APP_PID")"
    sleep "$IDLE_SECONDS"
    rss_kib="$(ps -o rss= -p "$APP_PID" | tr -d ' ')"
    if [[ -z "$rss_kib" ]]; then
        echo "error: could not read RSS of pid $APP_PID" >&2
        stop_app "$APP_PID"
        exit 1
    fi
    stop_app "$APP_PID"
    START_SAMPLES+=("$ms")
    RSS_SAMPLES+=("$rss_kib")
    log "startup run $run/$RUNS: ${ms} ms, rss ${rss_kib} KiB"
done

# Медиану MiB считаем по KiB-выборке, чтобы не терять точность.
RSS_MEDIAN_KIB="$(median_of "${RSS_SAMPLES[@]}")"
RSS_MEDIAN_MIB="$(LC_ALL=C awk -v k="$RSS_MEDIAN_KIB" 'BEGIN { printf "%.1f", k / 1024 }')"
RSS_MIN_MIB="$(LC_ALL=C awk -v k="$(min_of "${RSS_SAMPLES[@]}")" 'BEGIN { printf "%.1f", k / 1024 }')"
RSS_MAX_MIB="$(LC_ALL=C awk -v k="$(max_of "${RSS_SAMPLES[@]}")" 'BEGIN { printf "%.1f", k / 1024 }')"

LIST_LS_MED="$(metric_field "$LIST_OUT" list_ls median_ms)"
LIST_LS_MIN="$(metric_field "$LIST_OUT" list_ls min_ms)"
LIST_LS_MAX="$(metric_field "$LIST_OUT" list_ls max_ms)"
LIST_ATTRS_MED="$(metric_field "$LIST_OUT" list_attrs median_ms)"
LIST_ATTRS_MIN="$(metric_field "$LIST_OUT" list_attrs min_ms)"
LIST_ATTRS_MAX="$(metric_field "$LIST_OUT" list_attrs max_ms)"
LIST_COUNT="$(metric_field "$LIST_OUT" list_ls count)"

COPY_MED="$(metric_field "$COPY_OUT" copy_file median_ms)"
COPY_MIN="$(metric_field "$COPY_OUT" copy_file min_ms)"
COPY_MAX="$(metric_field "$COPY_OUT" copy_file max_ms)"
COPY_MIB_S="$(metric_field "$COPY_OUT" copy_file mib_per_s)"
COPY_SIZE="$(metric_field "$COPY_OUT" copy_file size_bytes)"

ZIP_MED="$(metric_field "$ZIP_OUT" zip_open median_ms)"
ZIP_MIN="$(metric_field "$ZIP_OUT" zip_open min_ms)"
ZIP_MAX="$(metric_field "$ZIP_OUT" zip_open max_ms)"
ZIP_COUNT="$(metric_field "$ZIP_OUT" zip_open entries)"

JAVA_VERSION="$("$JAVA" -version 2>&1 | head -n 1)"
PROBE_COMMIT="$(git -C "$PROBE" rev-parse --short HEAD 2>/dev/null || echo unknown)"
HOST_INFO="$(uname -srm)"
CPU_INFO="$(sysctl -n machdep.cpu.brand_string 2>/dev/null || echo unknown)"

echo "# muCommander Java original baseline"
echo "probe_commit=$PROBE_COMMIT"
echo "java=$JAVA_VERSION"
echo "host=$HOST_INFO"
echo "cpu=$CPU_INFO"
echo "RUNS=$RUNS MICRO_RUNS=$MICRO_RUNS COPY_RUNS=$COPY_RUNS WARMUPS=$WARMUPS COPY_WARMUPS=$COPY_WARMUPS IDLE_SECONDS=$IDLE_SECONDS"
echo "RESULT startup_to_ui_ms median=$(median_of "${START_SAMPLES[@]}") min=$(min_of "${START_SAMPLES[@]}") max=$(max_of "${START_SAMPLES[@]}") runs=$RUNS"
echo "RESULT rss_idle_mib median=$RSS_MEDIAN_MIB min=$RSS_MIN_MIB max=$RSS_MAX_MIB runs=$RUNS"
echo "RESULT list_ls_10k_ms median=$LIST_LS_MED min=$LIST_LS_MIN max=$LIST_LS_MAX runs=$MICRO_RUNS count=$LIST_COUNT"
echo "RESULT list_attrs_10k_ms median=$LIST_ATTRS_MED min=$LIST_ATTRS_MIN max=$LIST_ATTRS_MAX runs=$MICRO_RUNS count=$LIST_COUNT"
echo "RESULT copy_file_ms median=$COPY_MED min=$COPY_MIN max=$COPY_MAX runs=$COPY_RUNS size_bytes=$COPY_SIZE mib_per_s=$COPY_MIB_S"
echo "RESULT zip_open_10k_ms median=$ZIP_MED min=$ZIP_MIN max=$ZIP_MAX runs=$MICRO_RUNS entries=$ZIP_COUNT"
