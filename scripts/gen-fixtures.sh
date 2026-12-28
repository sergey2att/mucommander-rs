#!/usr/bin/env bash
# Generates docs/fixtures golden outputs from the Java muCommander original (stage 0.3).
#
# Requirements: JDK 17+, git, network on first build (Gradle downloads dependencies).
#
# Переменные окружения:
#   MUCOMMANDER_PROBE  путь к клону оригинала (по умолчанию /tmp/mucommander-probe)
#   FIXTURES_DIR       каталог фикстур (по умолчанию docs/fixtures)
#
# Скрипт компилирует scripts/gen-fixtures/Fixtures.java против собранных классов
# оригинала и перезаписывает:
#   listing/listing.tsv
#   filters/results.tsv
#   conf/values.tsv, conf/operations.tsv, conf/xml_reader.tsv,
#   conf/properties_reader.tsv, conf/properties_writer.tsv,
#   conf/xml/{basic,empty,empty_items}.xml
#   canonizer/canonizer.tsv
#   archives/sample.zip, archives/sample.tar, archives/zip-extracted.tsv, archives/tar-extracted.tsv
#   localization/strings_{en,ru,de}.tsv, format_{en,ru,de}.tsv,
#   localization/available_languages.tsv, localization/language_names.tsv
#
# Входные данные (коммитятся в репозиторий и правятся вручную):
#   listing/tree.tsv, canonizer/cases.tsv, archives/spec.tsv

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

PROBE="${MUCOMMANDER_PROBE:-/tmp/mucommander-probe}"
FIXTURES="${FIXTURES_DIR:-$ROOT/docs/fixtures}"
CLASSES="$ROOT/target/gen-fixtures/classes"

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

log() { echo "[gen-fixtures] $*" >&2; }

if [[ ! -d "$PROBE" ]]; then
    log "clone muCommander into $PROBE"
    git clone --depth 1 https://github.com/mucommander/mucommander "$PROBE" >&2
fi
PROBE="$(cd "$PROBE" && pwd)"
[[ -x "$PROBE/gradlew" ]] || { echo "error: $PROBE/gradlew not found" >&2; exit 1; }

ARGS_FILE="$PROBE/build/runJpms/args.txt"
if [[ ! -f "$ARGS_FILE" ]]; then
    log "build Java original (runJpms -h) ..."
    (cd "$PROBE" && ./gradlew --console=plain runJpms --args="-h" >&2)
fi
[[ -f "$ARGS_FILE" ]] || { echo "error: $ARGS_FILE was not generated" >&2; exit 1; }

CP1="$(sed -n '/^--class-path$/{n;p;q;}' "$ARGS_FILE")"
CP2="$(sed -n '/^--module-path$/{n;p;q;}' "$ARGS_FILE")"
if [[ -z "$CP1" || -z "$CP2" ]]; then
    echo "error: failed to read classpath/module-path from $ARGS_FILE" >&2
    exit 1
fi
CP="$CP1:$CP2"

PROBE_COMMIT="$(git -C "$PROBE" rev-parse HEAD 2>/dev/null || echo unknown)"
log "compile Fixtures.java (probe commit ${PROBE_COMMIT:0:7}) ..."
mkdir -p "$CLASSES" "$FIXTURES"
"$JAVAC" -encoding UTF-8 -cp "$CP" -d "$CLASSES" "$ROOT/scripts/gen-fixtures/Fixtures.java"

log "generate core fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" core >/dev/null

log "generate conf fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" conf >/dev/null

for locale in en ru de; do
    log "generate localization fixtures for locale=$locale ..."
    "$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
        -Duser.language="$locale" -Duser.country= \
        -Dfixture.commit="$PROBE_COMMIT" \
        -cp "$CLASSES:$CP" Fixtures "$FIXTURES" localization "$locale" >/dev/null
done

log "done"
