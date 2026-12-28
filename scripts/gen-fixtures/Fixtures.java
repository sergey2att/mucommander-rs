import com.mucommander.commons.file.AbstractFile;
import com.mucommander.commons.file.DefaultPathCanonizer;
import com.mucommander.commons.file.FileFactory;
import com.mucommander.commons.file.FilePermissions;
import com.mucommander.commons.file.archive.zip.ZipArchiveFile;
import com.mucommander.translator.TranslationServiceProvider;
import com.mucommander.translator.Translator;
import org.apache.commons.compress.archivers.tar.TarArchiveEntry;
import org.apache.commons.compress.archivers.tar.TarArchiveOutputStream;

import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.attribute.FileTime;
import java.nio.file.attribute.PosixFilePermissions;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.Enumeration;
import java.util.HexFormat;
import java.util.List;
import java.util.Locale;
import java.util.ResourceBundle;
import java.util.TreeSet;
import java.util.zip.CRC32;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

import com.mucommander.commons.file.filter.AbstractFileFilter;
import com.mucommander.commons.file.filter.AndFileFilter;
import com.mucommander.commons.file.filter.AttributeFileFilter;
import com.mucommander.commons.file.filter.ContainsFilenameFilter;
import com.mucommander.commons.file.filter.ContainsPathFilter;
import com.mucommander.commons.file.filter.EndsWithFilenameFilter;
import com.mucommander.commons.file.filter.EndsWithPathFilter;
import com.mucommander.commons.file.filter.EqualsFilenameFilter;
import com.mucommander.commons.file.filter.EqualsPathFilter;
import com.mucommander.commons.file.filter.ExtensionFilenameFilter;
import com.mucommander.commons.file.filter.OrFileFilter;
import com.mucommander.commons.file.filter.RegexpFilenameFilter;
import com.mucommander.commons.file.filter.RegexpPathFilter;
import com.mucommander.commons.file.filter.StartsWithFilenameFilter;
import com.mucommander.commons.file.filter.StartsWithPathFilter;
import com.mucommander.commons.file.archive.tar.TarArchiveFile;

/**
 * Harness that captures reference outputs from the original Java muCommander (stage 0.3).
 *
 * Usage:
 *   Fixtures <docs/fixtures dir> core
 *   Fixtures <docs/fixtures dir> localization <locale-tag>
 *
 * The JVM locale for the localization mode is set by scripts/gen-fixtures.sh via
 * -Duser.language and -Duser.country, because TranslationServiceProvider reads Locale.getDefault().
 */
public final class Fixtures {

    private Fixtures() {}

    public static void main(String[] args) throws Exception {
        if (args.length < 2) {
            throw new IllegalArgumentException("usage: Fixtures <docs/fixtures> <core|localization> [locale]");
        }
        Path fixtures = Paths.get(args[0]).toAbsolutePath().normalize();
        switch (args[1]) {
            case "core" -> generateCore(fixtures);
            case "localization" -> {
                if (args.length < 3) {
                    throw new IllegalArgumentException("localization mode requires a locale tag");
                }
                generateLocalization(fixtures.resolve("localization"), args[2]);
            }
            default -> throw new IllegalArgumentException("unknown mode: " + args[1]);
        }
    }

    // ---------------------------------------------------------------- core

    private static void generateCore(Path fixtures) throws Exception {
        Path treeSpec = fixtures.resolve("listing/tree.tsv");
        List<TreeRow> tree = readTree(treeSpec);
        Path temp = Files.createTempDirectory("mc-fixtures-");
        try {
            buildTree(temp, tree);
            writeListing(fixtures.resolve("listing/listing.tsv"), temp);
            writeFilters(fixtures.resolve("filters/results.tsv"), temp);
        } finally {
            deleteRecursively(temp);
        }
        writeCanonizer(fixtures.resolve("canonizer/cases.tsv"), fixtures.resolve("canonizer/canonizer.tsv"));
        writeArchives(fixtures.resolve("archives"));
    }

    private record TreeRow(String path, String kind, String mode, Long mtimeMillis, String contentOrTarget) {}

    private static List<TreeRow> readTree(Path file) throws Exception {
        List<String[]> rows = readTsv(file);
        List<TreeRow> out = new ArrayList<>();
        for (String[] cols : rows) {
            if (cols.length != 5) {
                throw new IllegalStateException("tree.tsv: expected 5 columns, got " + cols.length);
            }
            Long mtime = "-".equals(cols[3]) ? null : Long.parseLong(cols[3]);
            out.add(new TreeRow(cols[0], cols[1], cols[2], mtime, cols[4]));
        }
        return out;
    }

    private static List<String[]> readTsv(Path file) throws Exception {
        List<String[]> rows = new ArrayList<>();
        boolean headerSeen = false;
        for (String line : Files.readAllLines(file, StandardCharsets.UTF_8)) {
            if (line.isBlank() || line.startsWith("#")) {
                continue;
            }
            if (!headerSeen) {
                headerSeen = true;
                continue;
            }
            rows.add(line.split("\t", -1));
        }
        if (!headerSeen) {
            throw new IllegalStateException("no header in " + file);
        }
        return rows;
    }

    private static void buildTree(Path root, List<TreeRow> tree) throws Exception {
        for (TreeRow row : tree) {
            if ("dir".equals(row.kind)) {
                Files.createDirectories(root.resolve(row.path));
            }
        }
        for (TreeRow row : tree) {
            if ("file".equals(row.kind)) {
                Path path = root.resolve(row.path);
                Path parent = path.getParent();
                if (parent != null) {
                    Files.createDirectories(parent);
                }
                byte[] content = "-".equals(row.contentOrTarget)
                        ? new byte[0]
                        : row.contentOrTarget.getBytes(StandardCharsets.UTF_8);
                Files.write(path, content);
            }
        }
        for (TreeRow row : tree) {
            if ("symlink".equals(row.kind)) {
                Files.createSymbolicLink(root.resolve(row.path), Paths.get(row.contentOrTarget));
            }
        }
        for (TreeRow row : tree) {
            if ("file".equals(row.kind) && row.mtimeMillis != null) {
                Files.setLastModifiedTime(root.resolve(row.path), FileTime.fromMillis(row.mtimeMillis));
            }
        }
        List<TreeRow> dirs = new ArrayList<>();
        for (TreeRow row : tree) {
            if ("dir".equals(row.kind)) {
                dirs.add(row);
            }
        }
        dirs.sort(Comparator.comparingInt((TreeRow r) -> r.path.length()).reversed());
        for (TreeRow row : dirs) {
            if (row.mtimeMillis != null) {
                Files.setLastModifiedTime(root.resolve(row.path), FileTime.fromMillis(row.mtimeMillis));
            }
        }
        for (TreeRow row : tree) {
            if (!"symlink".equals(row.kind)) {
                Files.setPosixFilePermissions(
                        root.resolve(row.path),
                        PosixFilePermissions.fromString(symbolicMode(row.mode)));
            }
        }
    }

    private static String symbolicMode(String octal) {
        int value = Integer.parseInt(octal, 8);
        StringBuilder sb = new StringBuilder(9);
        int[] bits = {0400, 0200, 0100, 0040, 0020, 0010, 0004, 0002, 0001};
        char[] chars = {'r', 'w', 'x', 'r', 'w', 'x', 'r', 'w', 'x'};
        for (int i = 0; i < bits.length; i++) {
            sb.append((value & bits[i]) != 0 ? chars[i] : '-');
        }
        return sb.toString();
    }

    private static void deleteRecursively(Path root) throws Exception {
        if (!Files.exists(root)) {
            return;
        }
        try (var stream = Files.walk(root)) {
            List<Path> paths = stream.sorted(Comparator.reverseOrder()).toList();
            for (Path p : paths) {
                Files.deleteIfExists(p);
            }
        }
    }

    private static String octal4(int value) {
        return String.format(Locale.ROOT, "%04o", value);
    }

    private static String sourceHeader(String what) {
        String commit = System.getProperty("fixture.commit", "unknown");
        return "# source: muCommander @ " + commit + " (" + what + ")";
    }

    // ------------------------------------------------------------- listing

    private static void writeListing(Path out, Path root) throws Exception {
        AbstractFile dir = FileFactory.getFile(root.toString());
        AbstractFile[] children = dir.ls();
        Arrays.sort(children, Comparator.comparing(AbstractFile::getName));

        List<String> lines = new ArrayList<>();
        lines.add("# fixture: directory listing with attributes and permissions");
        lines.add(sourceHeader("LocalFile.ls, AbstractFile attributes and getPermissionsString"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# input: listing/tree.tsv (rows sorted by Java String.compareTo on name)");
        lines.add("# columns: name dir symlink hidden exists size date_ms perms perm_int perm_mask");
        lines.add(String.join("\t", "name", "dir", "symlink", "hidden", "exists", "size", "date_ms",
                "perms", "perm_int", "perm_mask"));
        for (AbstractFile child : children) {
            boolean isDir = child.isDirectory();
            FilePermissions permissions = child.getPermissions();
            lines.add(String.join("\t",
                    child.getName(),
                    isDir ? "1" : "0",
                    child.isSymlink() ? "1" : "0",
                    child.isHidden() ? "1" : "0",
                    child.exists() ? "1" : "0",
                    isDir ? "-" : Long.toString(child.getSize()),
                    Long.toString(child.getDate()),
                    child.getPermissionsString(),
                    octal4(permissions.getIntValue()),
                    octal4(permissions.getMask().getIntValue())));
        }
        writeLines(out, lines);
    }

    // ------------------------------------------------------------- filters

    private record FilterCase(String id, String spec, AbstractFileFilter filter) {}

    private static void writeFilters(Path out, Path root) throws Exception {
        AbstractFile dir = FileFactory.getFile(root.toString());
        AbstractFile[] children = dir.ls();
        Arrays.sort(children, Comparator.comparing(AbstractFile::getName));
        String rootPath = dir.getAbsolutePath(false);

        List<FilterCase> cases = new ArrayList<>();
        cases.add(new FilterCase("ext_txt_ci",
                "ExtensionFilenameFilter([\".txt\"], caseSensitive=false, inverted=false)",
                new ExtensionFilenameFilter(".txt")));
        cases.add(new FilterCase("ext_txt_cs",
                "ExtensionFilenameFilter([\".txt\"], caseSensitive=true, inverted=false)",
                new ExtensionFilenameFilter(".txt", true, false)));
        cases.add(new FilterCase("ext_txt_zip_ci",
                "ExtensionFilenameFilter([\".txt\", \".zip\"], caseSensitive=false, inverted=false)",
                new ExtensionFilenameFilter(new String[]{".txt", ".zip"})));
        cases.add(new FilterCase("ext_zip_inverted",
                "ExtensionFilenameFilter([\".zip\"], caseSensitive=false, inverted=true)",
                new ExtensionFilenameFilter(".zip", false, true)));
        cases.add(new FilterCase("starts_run_ci",
                "StartsWithFilenameFilter(\"run\", caseSensitive=false, inverted=false)",
                new StartsWithFilenameFilter("run", false, false)));
        cases.add(new FilterCase("starts_read_cs",
                "StartsWithFilenameFilter(\"Read\", caseSensitive=true, inverted=false)",
                new StartsWithFilenameFilter("Read", true, false)));
        cases.add(new FilterCase("starts_readme_inverted",
                "StartsWithFilenameFilter(\"readme\", caseSensitive=false, inverted=true)",
                new StartsWithFilenameFilter("readme", false, true)));
        cases.add(new FilterCase("ends_txt_ci",
                "EndsWithFilenameFilter(\".TXT\", caseSensitive=false, inverted=false)",
                new EndsWithFilenameFilter(".TXT", false, false)));
        cases.add(new FilterCase("ends_txt_cs",
                "EndsWithFilenameFilter(\".TXT\", caseSensitive=true, inverted=false)",
                new EndsWithFilenameFilter(".TXT", true, false)));
        cases.add(new FilterCase("contains_ote_ci",
                "ContainsFilenameFilter(\"OTE\", caseSensitive=false, inverted=false)",
                new ContainsFilenameFilter("OTE", false, false)));
        cases.add(new FilterCase("contains_Read_cs",
                "ContainsFilenameFilter(\"Read\", caseSensitive=true, inverted=false)",
                new ContainsFilenameFilter("Read", true, false)));
        cases.add(new FilterCase("equals_notes_cs",
                "EqualsFilenameFilter(\"notes.md\", caseSensitive=true, inverted=false)",
                new EqualsFilenameFilter("notes.md", true, false)));
        cases.add(new FilterCase("equals_readme_ci",
                "EqualsFilenameFilter(\"readme.txt\", caseSensitive=false, inverted=false)",
                new EqualsFilenameFilter("readme.txt", false, false)));
        cases.add(new FilterCase("equals_notes_inverted",
                "EqualsFilenameFilter(\"notes.md\", caseSensitive=true, inverted=true)",
                new EqualsFilenameFilter("notes.md", true, true)));
        cases.add(new FilterCase("regexp_txt_md_ci",
                "RegexpFilenameFilter(\".*\\\\.(txt|md)\", caseSensitive=false, inverted=false)",
                new RegexpFilenameFilter(".*\\.(txt|md)", false, false)));
        cases.add(new FilterCase("regexp_lower_txt_cs",
                "RegexpFilenameFilter(\"[a-z]+\\\\.txt\", caseSensitive=true, inverted=false)",
                new RegexpFilenameFilter("[a-z]+\\.txt", true, false)));
        cases.add(new FilterCase("attr_directory",
                "AttributeFileFilter(DIRECTORY, inverted=false)",
                new AttributeFileFilter(AttributeFileFilter.FileAttribute.DIRECTORY)));
        cases.add(new FilterCase("attr_file",
                "AttributeFileFilter(FILE, inverted=false)",
                new AttributeFileFilter(AttributeFileFilter.FileAttribute.FILE)));
        cases.add(new FilterCase("attr_symlink",
                "AttributeFileFilter(SYMLINK, inverted=false)",
                new AttributeFileFilter(AttributeFileFilter.FileAttribute.SYMLINK)));
        cases.add(new FilterCase("attr_hidden",
                "AttributeFileFilter(HIDDEN, inverted=false)",
                new AttributeFileFilter(AttributeFileFilter.FileAttribute.HIDDEN)));
        cases.add(new FilterCase("and_txt_file",
                "AndFileFilter(ExtensionFilenameFilter([\".txt\"]), AttributeFileFilter(FILE))",
                new AndFileFilter(new ExtensionFilenameFilter(".txt"),
                        new AttributeFileFilter(AttributeFileFilter.FileAttribute.FILE))));
        cases.add(new FilterCase("and_txt_not_hidden",
                "AndFileFilter(ExtensionFilenameFilter([\".txt\"]), AttributeFileFilter(HIDDEN, inverted=true))",
                new AndFileFilter(new ExtensionFilenameFilter(".txt"),
                        new AttributeFileFilter(AttributeFileFilter.FileAttribute.HIDDEN, true))));
        cases.add(new FilterCase("or_sh_md",
                "OrFileFilter(ExtensionFilenameFilter([\".sh\"]), ExtensionFilenameFilter([\".md\"]))",
                new OrFileFilter(new ExtensionFilenameFilter(".sh"), new ExtensionFilenameFilter(".md"))));
        cases.add(new FilterCase("path_starts_sub",
                "StartsWithPathFilter(\"<ROOT>/sub\", caseSensitive=true, inverted=false)",
                new StartsWithPathFilter(rootPath + "/sub", true, false)));
        cases.add(new FilterCase("path_equals_notes",
                "EqualsPathFilter(\"<ROOT>/notes.md\", caseSensitive=true, inverted=false)",
                new EqualsPathFilter(rootPath + "/notes.md", true, false)));
        cases.add(new FilterCase("path_ends_txt_cs",
                "EndsWithPathFilter(\".txt\", caseSensitive=true, inverted=false)",
                new EndsWithPathFilter(".txt", true, false)));
        cases.add(new FilterCase("path_contains_subdir",
                "ContainsPathFilter(\"/subdir/\", caseSensitive=true, inverted=false)",
                new ContainsPathFilter("/subdir/", true, false)));
        cases.add(new FilterCase("path_regexp_notes",
                "RegexpPathFilter(\".*/notes\\\\.md\", caseSensitive=true, inverted=false)",
                new RegexpPathFilter(".*/notes\\.md", true, false)));

        List<String> lines = new ArrayList<>();
        lines.add("# fixture: file filters over the listing/tree.tsv directory");
        lines.add(sourceHeader("com.mucommander.commons.file.filter classes on LocalFile.ls output"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# <ROOT> is the absolute path of the temporary fixture directory");
        lines.add("# output preserves Java String.compareTo name order; '-' means no matches");
        lines.add("# columns: case_id filter accepted");
        for (FilterCase c : cases) {
            AbstractFile[] matched = c.filter.filter(children);
            String accepted = matched.length == 0
                    ? "-"
                    : String.join("|", Arrays.stream(matched).map(AbstractFile::getName).toList());
            lines.add(c.id + "\t" + c.spec + "\t" + accepted);
        }
        writeLines(out, lines);
    }

    // ----------------------------------------------------------- canonizer

    private static void writeCanonizer(Path casesFile, Path out) throws Exception {
        List<String[]> rows = readTsv(casesFile);
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: DefaultPathCanonizer results");
        lines.add(sourceHeader("DefaultPathCanonizer.canonize"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# input: canonizer/cases.tsv");
        lines.add("# columns: case_id separator tilde_replacement input output");
        lines.add(String.join("\t", "case_id", "separator", "tilde_replacement", "input", "output"));
        for (String[] cols : rows) {
            if (cols.length != 4) {
                throw new IllegalStateException("cases.tsv: expected 4 columns, got " + cols.length);
            }
            String tilde = "-".equals(cols[2]) ? null : cols[2];
            String canonized = new DefaultPathCanonizer(cols[1], tilde).canonize(cols[3]);
            lines.add(String.join("\t", cols[0], cols[1], cols[2], cols[3], canonized));
        }
        writeLines(out, lines);
    }

    // ------------------------------------------------------------ archives

    private record ArchiveRow(String path, String kind, String mode, long mtimeMillis, byte[] content) {}

    private static void writeArchives(Path dir) throws Exception {
        List<String[]> raw = readTsv(dir.resolve("spec.tsv"));
        List<ArchiveRow> rows = new ArrayList<>();
        for (String[] cols : raw) {
            if (cols.length != 5) {
                throw new IllegalStateException("archives/spec.tsv: expected 5 columns, got " + cols.length);
            }
            byte[] content = "-".equals(cols[4]) ? new byte[0] : HexFormat.of().parseHex(cols[4]);
            rows.add(new ArchiveRow(cols[0], cols[1], cols[2], Long.parseLong(cols[3]), content));
        }

        Path zipPath = dir.resolve("sample.zip");
        Path tarPath = dir.resolve("sample.tar");
        writeZip(zipPath, rows);
        writeTar(tarPath, rows);

        List<ExtractRow> zipRows = extractArchive(new ZipArchiveFile(FileFactory.getFile(zipPath.toString())));
        List<ExtractRow> tarRows = extractArchive(new TarArchiveFile(FileFactory.getFile(tarPath.toString())));
        writeExtracted(dir.resolve("zip-extracted.tsv"), zipRows,
                "ZipArchiveFile + AbstractArchiveEntryFile.getInputStream");
        writeExtracted(dir.resolve("tar-extracted.tsv"), tarRows,
                "TarArchiveFile + AbstractArchiveEntryFile.getInputStream");
    }

    private static void writeZip(Path zipPath, List<ArchiveRow> rows) throws Exception {
        try (ZipOutputStream out = new ZipOutputStream(Files.newOutputStream(zipPath))) {
            for (ArchiveRow row : rows) {
                ZipEntry entry = new ZipEntry(row.path);
                entry.setMethod(ZipEntry.STORED);
                entry.setTime(row.mtimeMillis);
                entry.setSize(row.content.length);
                entry.setCompressedSize(row.content.length);
                CRC32 crc = new CRC32();
                crc.update(row.content);
                entry.setCrc(crc.getValue());
                out.putNextEntry(entry);
                if (row.content.length > 0) {
                    out.write(row.content);
                }
                out.closeEntry();
            }
        }
    }

    private static void writeTar(Path tarPath, List<ArchiveRow> rows) throws Exception {
        try (OutputStream os = Files.newOutputStream(tarPath);
             TarArchiveOutputStream out = new TarArchiveOutputStream(os)) {
            for (ArchiveRow row : rows) {
                TarArchiveEntry entry = new TarArchiveEntry(row.path);
                entry.setMode(Integer.parseInt(row.mode, 8));
                entry.setSize(row.content.length);
                entry.setModTime(row.mtimeMillis);
                entry.setUserId(0);
                entry.setGroupId(0);
                entry.setUserName("");
                entry.setGroupName("");
                out.putArchiveEntry(entry);
                if (row.content.length > 0) {
                    out.write(row.content);
                }
                out.closeArchiveEntry();
            }
        }
    }

    private record ExtractRow(
            String path,
            boolean directory,
            long size,
            String permissions,
            String permInt,
            String permMask,
            String contentHex) {}

    private static List<ExtractRow> extractArchive(AbstractFile archive) throws Exception {
        List<ExtractRow> rows = new ArrayList<>();
        walkArchive(archive, "", rows);
        rows.sort(Comparator.comparing(ExtractRow::path));
        return rows;
    }

    private static void walkArchive(AbstractFile dir, String prefix, List<ExtractRow> rows) throws Exception {
        AbstractFile[] children = dir.ls();
        Arrays.sort(children, Comparator.comparing(AbstractFile::getName));
        for (AbstractFile child : children) {
            String rel = prefix.isEmpty() ? child.getName() : prefix + "/" + child.getName();
            boolean isDir = child.isDirectory();
            String contentHex = "-";
            if (!isDir) {
                byte[] content;
                try (InputStream in = child.getInputStream()) {
                    content = in.readAllBytes();
                }
                contentHex = HexFormat.of().formatHex(content);
            }
            FilePermissions p = child.getPermissions();
            rows.add(new ExtractRow(
                    rel,
                    isDir,
                    isDir ? 0 : child.getSize(),
                    child.getPermissionsString(),
                    octal4(p.getIntValue()),
                    octal4(p.getMask().getIntValue()),
                    contentHex));
            if (isDir) {
                walkArchive(child, rel, rows);
            }
        }
    }

    private static void writeExtracted(Path out, List<ExtractRow> rows, String source) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: archive entries and contents after unpacking through the original archive API");
        lines.add(sourceHeader(source));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# input: archives/sample.zip or archives/sample.tar (built from archives/spec.tsv)");
        lines.add("# columns: path dir size perms perm_int perm_mask content_hex ('-' for directories)");
        lines.add(String.join("\t", "path", "dir", "size", "perms", "perm_int", "perm_mask", "content_hex"));
        for (ExtractRow row : rows) {
            lines.add(String.join("\t",
                    row.path,
                    row.directory ? "1" : "0",
                    Long.toString(row.size),
                    row.permissions,
                    row.permInt,
                    row.permMask,
                    row.contentHex));
        }
        writeLines(out, lines);
    }

    // -------------------------------------------------------- localization

    private record FormatCase(String id, String key, String[] params) {}

    private static void generateLocalization(Path dir, String localeTag) throws Exception {
        TranslationServiceProvider provider = new TranslationServiceProvider();
        ResourceBundle dictionary = provider.getDictionaryBundle();

        TreeSet<String> keys = new TreeSet<>();
        for (Enumeration<String> e = dictionary.getKeys(); e.hasMoreElements(); ) {
            keys.add(e.nextElement());
        }
        List<String> strings = new ArrayList<>();
        strings.add("# fixture: localization dictionary strings");
        strings.add(sourceHeader("Translator.get(key) for locale=" + localeTag
                + " via TranslationServiceProvider"));
        strings.add("# regenerated_by: scripts/gen-fixtures.sh");
        strings.add("# columns: key value (escaped: \\\\, \\t, \\n, \\r)");
        strings.add("key\tvalue");
        for (String key : keys) {
            strings.add(key + "\t" + escapeField(Translator.get(key)));
        }
        writeLines(dir.resolve("strings_" + localeTag + ".tsv"), strings);

        List<FormatCase> cases = List.of(
                new FormatCase("nb_files", "nb_files", new String[]{"3"}),
                new FormatCase("nb_folders", "nb_folders", new String[]{"12"}),
                new FormatCase("creating_file", "creating_file", new String[]{"notes.txt"}),
                new FormatCase("file_already_exists", "file_already_exists", new String[]{"report.txt"}),
                new FormatCase("invalid_path", "invalid_path", new String[]{"/tmp/a b"}),
                new FormatCase("selected_files", "status_bar.selected_files", new String[]{"2", "5"}),
                new FormatCase("folder_missing", "this_folder_does_not_exist", new String[]{"/nope"}),
                new FormatCase("dont_save", "dont_save", new String[]{}),
                new FormatCase("permissions_user", "permissions.user", new String[]{}),
                new FormatCase("toggle_hidden_label", "ToggleHiddenFiles.label", new String[]{}),
                new FormatCase("missing_key", "no_such_key", new String[]{"x"}));
        List<String> formatLines = new ArrayList<>();
        formatLines.add("# fixture: Translator.get(key, params...) formatting for locale=" + localeTag);
        formatLines.add(sourceHeader("Translator.get with MessageFormat parameters and $[...] resolution"));
        formatLines.add("# regenerated_by: scripts/gen-fixtures.sh");
        formatLines.add("# columns: case_id key params output ('|' separates params, '-' = none)");
        formatLines.add("case_id\tkey\tparams\toutput");
        for (FormatCase c : cases) {
            String output = Translator.get(c.key, (Object[]) c.params);
            String params = c.params.length == 0 ? "-" : String.join("|", c.params);
            formatLines.add(c.id + "\t" + c.key + "\t" + escapeField(params) + "\t" + escapeField(output));
        }
        writeLines(dir.resolve("format_" + localeTag + ".tsv"), formatLines);

        TreeSet<String> available = new TreeSet<>();
        for (Locale locale : provider.getAvailableLanguages()) {
            available.add(locale.toLanguageTag());
        }
        List<String> langLines = new ArrayList<>();
        langLines.add("# fixture: available translation locales");
        langLines.add(sourceHeader("TranslationServiceProvider.getAvailableLanguages"));
        langLines.add("# regenerated_by: scripts/gen-fixtures.sh");
        langLines.add("language_tag");
        langLines.addAll(available);
        writeLines(dir.resolve("available_languages.tsv"), langLines);

        ResourceBundle languages = provider.getLanguagesBundle();
        TreeSet<String> languageKeys = new TreeSet<>();
        for (Enumeration<String> e = languages.getKeys(); e.hasMoreElements(); ) {
            languageKeys.add(e.nextElement());
        }
        List<String> nameLines = new ArrayList<>();
        nameLines.add("# fixture: localized language display names");
        nameLines.add(sourceHeader("TranslationServiceProvider.getLanguagesBundle"));
        nameLines.add("# regenerated_by: scripts/gen-fixtures.sh");
        nameLines.add("# columns: key name");
        nameLines.add("key\tname");
        for (String key : languageKeys) {
            nameLines.add(key + "\t" + escapeField(languages.getString(key)));
        }
        writeLines(dir.resolve("language_names.tsv"), nameLines);
    }

    private static String escapeField(String value) {
        StringBuilder sb = new StringBuilder(value.length());
        for (int i = 0; i < value.length(); i++) {
            char ch = value.charAt(i);
            switch (ch) {
                case '\\' -> sb.append("\\\\");
                case '\t' -> sb.append("\\t");
                case '\n' -> sb.append("\\n");
                case '\r' -> sb.append("\\r");
                default -> sb.append(ch);
            }
        }
        return sb.toString();
    }

    private static void writeLines(Path file, List<String> lines) throws Exception {
        Path parent = file.getParent();
        if (parent != null) {
            Files.createDirectories(parent);
        }
        Files.writeString(file, String.join("\n", lines) + "\n", StandardCharsets.UTF_8);
    }
}
