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
#   prefs/preferences.tsv, prefs/enums.tsv, prefs/defaults.tsv, prefs/backup.tsv,
#   prefs/migration_read.tsv, prefs/write_{mac,nonmac}.{tsv,xml},
#   prefs/folders.tsv
#   io/checksums.tsv, io/streams.tsv, io/base64.tsv, io/bom_stream.tsv,
#   io/bom_writer.tsv, io/bom_instance.tsv, io/bom_reader.tsv,
#   io/binary.tsv, io/byte_utils.tsv, io/encoding.tsv, io/throughput.tsv
#   canonizer/canonizer.tsv
#   url/urls.tsv, url/codec.tsv
#   file/methods.tsv, file/pairs.tsv, file/extensions.tsv,
#   file/permissions.tsv, file/pad_permissions.tsv, file/attributes.tsv,
#   file/synced_attributes.tsv
#   factory/credentials.tsv, factory/auth_exception.tsv, factory/proxy.tsv,
#   factory/cached.tsv, factory/cached_recursion.tsv, factory/file_factory.tsv
#   local/local.tsv, local/permissions_ops.tsv
#   ops/operations.tsv, ops/canonical_missing.tsv
#   util/path_utils.tsv, util/path_tokenizer.tsv, util/mime_types.tsv,
#   util/macos_system_folders.tsv, util/comparator.tsv, util/resolve.tsv
#   archives/sample.zip, archives/sample.tar, archives/zip-extracted.tsv, archives/tar-extracted.tsv,
#   archives/formats.tsv, archives/normalize.tsv, archives/entries.tsv,
#   archives/tree_nodes.tsv, archives/tree_find.tsv,
#   archives/providers.tsv, archives/single_names.tsv, archives/zip_names.tsv,
#   archives/zip-cases/*.zip, archives/iso_entries.tsv, archives/iso-cases/*.iso,
#   archives/ar_entries.tsv, archives/ar-cases/*.ar,
#   archives/cpio_entries.tsv, archives/cpio-cases/*.cpio,
#   archives/rpm_entries.tsv, archives/rpm-cases/*.rpm,
#   archives/lst_entries.tsv,
#   archives/sevenz_entries.tsv,
#   archives/rar_entries.tsv, archives/rar-cases/{rar4_store,rar5_store,
#   rar5_multipart.part1,rar5_multipart.part2}.rar
#   command/tokens.tsv, command/commands_xml.tsv, command/commands_empty.yaml,
#   command/commands_loaded.tsv, command/commands_written.yaml,
#   command/associations_events.tsv, command/associations_written.xml
#   process/tokens.tsv, process/async_listener.tsv
#   localization/strings_{en,ru,de}.tsv, format_{en,ru,de}.tsv,
#   localization/available_languages.tsv, localization/language_names.tsv
#   encoding/defaults.tsv, encoding/charsets.tsv
#   job/actions.tsv, job/collisions.tsv,
#   job/progress.tsv, job/status.tsv, job/collision_actions.tsv,
#   job/impl_status.tsv
#   text/duration.tsv, text/size_format.tsv, text/size_units.tsv,
#   text/date_format.tsv, text/date_separator.tsv
#   core/nullable_file.tsv, core/workable_folder.tsv, core/global_history.tsv,
#   core/local_history.tsv, core/browse_actions.tsv
#   os-linux/detection.tsv, os-linux/commands.tsv, os-linux/summary.tsv,
#   os-linux/trash.tsv,
#   os-macos/adapter.tsv, os-macos/commands.tsv, os-macos/open_with.tsv,
#   os-macos/trash.tsv, os-macos/applescript.tsv, os-macos/comments.tsv
#   (генерация os-macos требует хост macOS: Java-оригинал проверяет OsFamily.MAC_OS)
#
# Входные данные (коммитятся в репозиторий и правятся вручную):
#   listing/tree.tsv, canonizer/cases.tsv, archives/spec.tsv,
#   os-linux/cases.tsv (env/scripts сценариев детекторов и команд),
#   archives/lst-cases/basic.lst (шаблон с <BASE>),
#   archives/sevenz-cases/*.7z* (собраны 7zz, см. docs/fixtures/README.md),
#   archives/rar-cases/{crypted,solid,comment-hpw-password,unicode-entry}.rar
#   (тестовые архивы крейта unrar 0.5.8)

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
"$JAVAC" -encoding UTF-8 -cp "$CP" -d "$CLASSES" \
    "$ROOT/scripts/gen-fixtures/Fixtures.java" \
    "$ROOT/scripts/gen-fixtures/PrefsProbe.java"

log "generate core fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" core >/dev/null

log "generate archive fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" archive >/dev/null

log "generate conf fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" conf >/dev/null

log "generate url fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.home=/home/fixture \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" url >/dev/null

log "generate file fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.language=en -Duser.country=US -Duser.home=/home/fixture \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" file >/dev/null

log "generate factory fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.language=en -Duser.country=US -Duser.home=/home/fixture \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" factory >/dev/null

log "generate local fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" local >/dev/null

log "generate ops fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" ops >/dev/null

log "generate io fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" io >/dev/null

log "generate util fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Dos.name="Mac OS X" -Duser.home=/Users/fixture \
    -Duser.language=en -Duser.country=US \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" util >/dev/null

log "generate prefs fixtures into $FIXTURES ..."
# Два прогона: macOS-ветка write() сохраняет macosx.screen_menu_bar, не-mac удаляет.
for os_name in "Linux" "Mac OS X"; do
    "$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
        -Dos.name="$os_name" \
        -Dfixture.commit="$PROBE_COMMIT" \
        -cp "$CLASSES:$CP" Fixtures "$FIXTURES" prefs >/dev/null
done

log "generate prefs folders fixture ..."
FOLDERS_TSV="$FIXTURES/prefs/folders.tsv"
rm -f "$FOLDERS_TSV"
FOLD_TMP="$(mktemp -d)"
trap 'rm -rf "$FOLD_TMP"' EXIT
run_prefs_folder() {
    local case_id="$1" os_name="$2" home="$3"
    shift 3
    env -u XDG_CONFIG_HOME -u APPDATA "$@" \
        "$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
        -Dos.name="$os_name" -Duser.home="$home" \
        -Dfixture.commit="$PROBE_COMMIT" \
        -cp "$CLASSES:$CP" Fixtures "$FIXTURES" prefs-folder "$case_id" >/dev/null
}
run_prefs_folder macos_default "Mac OS X" "$FOLD_TMP/mac"
run_prefs_folder linux_no_xdg "Linux" "$FOLD_TMP/lin1"
run_prefs_folder linux_xdg "Linux" "$FOLD_TMP/lin2" XDG_CONFIG_HOME="$FOLD_TMP/xdg"
run_prefs_folder linux_xdg_migrate "Linux" "$FOLD_TMP/lin3" XDG_CONFIG_HOME="$FOLD_TMP/xdg2"

for locale in en ru de; do
    log "generate command fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.dir=/fixture/cwd \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" command >/dev/null

log "generate localization fixtures for locale=$locale ..."
    "$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
        -Duser.language="$locale" -Duser.country= \
        -Dfixture.commit="$PROBE_COMMIT" \
        -cp "$CLASSES:$CP" Fixtures "$FIXTURES" localization "$locale" >/dev/null
done

log "generate process fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" process >/dev/null

log "generate encoding fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" encoding >/dev/null

log "generate job fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Duser.language=en -Duser.country= \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" job >/dev/null

log "generate text fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Duser.language=en -Duser.country=US \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" text >/dev/null

log "generate location fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Duser.language=en -Duser.country= \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" location >/dev/null

log "generate os-linux fixtures into $FIXTURES ..."
"$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
    -Dfixture.commit="$PROBE_COMMIT" \
    -cp "$CLASSES:$CP" Fixtures "$FIXTURES" oslinux >/dev/null

if [[ "$(uname -s)" == "Darwin" ]]; then
    log "generate os-macos fixtures into $FIXTURES ..."
    "$JAVA" -Djava.awt.headless=true -Duser.timezone=UTC \
        -Dfixture.commit="$PROBE_COMMIT" \
        -cp "$CLASSES:$CP" Fixtures "$FIXTURES" osmacos >/dev/null
else
    log "skip os-macos fixtures (requires macOS host)"
fi

log "done"
