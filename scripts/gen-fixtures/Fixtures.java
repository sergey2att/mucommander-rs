import com.mucommander.commons.conf.Configuration;
import com.mucommander.commons.conf.ConfigurationBuilder;
import com.mucommander.commons.conf.ConfigurationEvent;
import com.mucommander.commons.conf.ConfigurationListener;
import com.mucommander.commons.conf.ValueList;
import com.mucommander.commons.conf.XmlConfigurationWriter;
import com.mucommander.commons.file.AbstractFile;
import com.mucommander.commons.file.AuthException;
import com.mucommander.commons.file.Authenticator;
import com.mucommander.commons.file.AuthenticationType;
import com.mucommander.commons.file.CachedFile;
import com.mucommander.commons.file.Credentials;
import com.mucommander.commons.file.DefaultPathCanonizer;
import com.mucommander.commons.file.DefaultSchemeHandler;
import com.mucommander.commons.file.DefaultSchemeParser;
import com.mucommander.commons.file.DummyFile;
import com.mucommander.commons.file.MacOsSystemFolder;
import com.mucommander.commons.file.MimeTypes;
import com.mucommander.commons.file.FileOperation;
import com.mucommander.commons.file.FileURL;
import com.mucommander.commons.file.FileFactory;
import com.mucommander.commons.file.FileAttributes;
import com.mucommander.commons.file.FilePermissions;
import com.mucommander.commons.file.PermissionAccess;
import com.mucommander.commons.file.PermissionBits;
import com.mucommander.commons.file.PermissionType;
import com.mucommander.commons.file.ProxyFile;
import com.mucommander.commons.file.SimpleFileAttributes;
import com.mucommander.commons.file.SimpleFilePermissions;
import com.mucommander.commons.file.SyncedFileAttributes;
import com.mucommander.commons.file.protocol.ProtocolProvider;
import com.mucommander.commons.file.util.DestinationType;
import com.mucommander.commons.file.util.FileComparator;
import com.mucommander.commons.file.util.PathTokenizer;
import com.mucommander.commons.file.util.PathUtils;
import java.util.Collections;
import java.util.Map;
import com.mucommander.commons.file.archive.ar.ArFormatProvider;
import com.mucommander.commons.file.archive.cpio.CpioFormatProvider;
import com.mucommander.commons.file.archive.iso.IsoArchiveFile;
import com.mucommander.commons.file.archive.iso.IsoFormatProvider;
import com.mucommander.commons.file.archive.lst.LstFormatProvider;
import com.mucommander.commons.file.archive.rar.RarFormatProvider;
import com.mucommander.commons.file.archive.rpm.RpmFormatProvider;
import com.mucommander.commons.file.archive.sevenzip.SevenZipFormatProvider;
import com.mucommander.commons.file.archive.zip.ZipArchiveFile;
import com.mucommander.translator.TranslationServiceProvider;
import com.mucommander.translator.Translator;
import com.dd.plist.BinaryPropertyListWriter;
import com.dd.plist.NSString;
import com.mucommander.command.Command;
import com.mucommander.command.CommandManager;
import com.mucommander.conf.SystemIconsPolicy;
import com.mucommander.desktop.macos.OSXDesktopAdapter;
import com.mucommander.desktop.macos.OSXFileUtils;
import com.mucommander.desktop.macos.OSXTrash;
import com.mucommander.desktop.macos.XAttrUtils;
import com.mucommander.ui.icon.FileIcons;
import com.mucommander.ui.macos.AppleScript;
import org.apache.commons.compress.archivers.tar.TarArchiveEntry;
import org.apache.commons.compress.archivers.tar.TarArchiveOutputStream;

import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.net.MalformedURLException;
import java.net.URLDecoder;
import java.net.URLEncoder;
import java.lang.reflect.Modifier;
import java.io.OutputStream;
import java.io.StringReader;
import java.io.StringWriter;
import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.attribute.FileTime;
import java.nio.file.attribute.PosixFilePermissions;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Deque;
import java.util.Comparator;
import java.util.Date;
import java.util.Enumeration;
import java.util.HexFormat;
import java.util.List;
import java.util.Locale;
import java.util.Optional;
import java.util.Properties;
import java.util.Set;
import java.util.ResourceBundle;
import java.util.StringTokenizer;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.concurrent.CompletionStage;
import java.util.function.Function;
import java.util.zip.Adler32;
import java.util.zip.CRC32;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

import javax.swing.tree.DefaultMutableTreeNode;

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
import com.mucommander.commons.file.archive.ArchiveEntry;
import com.mucommander.commons.file.archive.ArchiveEntryTree;
import com.mucommander.commons.file.archive.ArchiveFormatProvider;
import com.mucommander.commons.file.archive.ArchiveEntryIterator;
import com.mucommander.commons.file.archive.AbstractArchiveFile;
import com.mucommander.commons.file.archive.bzip2.Bzip2ArchiveFile;
import com.mucommander.commons.file.archive.bzip2.Bzip2FormatProvider;
import com.mucommander.commons.file.archive.gzip.GzipArchiveFile;
import com.mucommander.commons.file.archive.gzip.GzipFormatProvider;
import com.mucommander.commons.file.archive.tar.TarArchiveFile;
import com.mucommander.commons.file.archive.tar.TarFormatProvider;
import com.mucommander.commons.file.archive.xz.XzArchiveFile;
import com.mucommander.commons.file.archive.xz.XzFormatProvider;
import com.mucommander.commons.file.archive.zip.ZipFormatProvider;
import com.mucommander.commons.file.archiver.Archiver;
import com.mucommander.conf.AppearanceMode;
import com.mucommander.conf.MuConfigurations;
import com.mucommander.conf.MuPreference;
import com.mucommander.conf.MuPreferences;
import com.mucommander.conf.PrefsProbe;
import com.mucommander.conf.SystemIconsPolicy;
import com.mucommander.io.backup.BackupInputStream;
import com.mucommander.io.backup.BackupOutputStream;
import com.mucommander.main.UserPreferencesDir;
import com.mucommander.commons.io.BinaryDetector;
import com.mucommander.commons.io.BoundedInputStream;
import com.mucommander.commons.io.BoundedOutputStream;
import com.mucommander.commons.io.ByteCounter;
import com.mucommander.commons.io.ByteUtils;
import com.mucommander.commons.io.ChecksumInputStream;
import com.mucommander.commons.io.CounterInputStream;
import com.mucommander.commons.io.CounterOutputStream;
import com.mucommander.commons.io.EncodingDetector;
import com.mucommander.commons.io.MultiOutputStream;
import com.mucommander.commons.io.RandomAccessInputStream;
import com.mucommander.commons.io.RandomAccessOutputStream;
import com.mucommander.commons.io.StreamUtils;
import com.mucommander.commons.io.ThroughputLimitInputStream;
import com.mucommander.commons.io.base64.Base64Decoder;
import com.mucommander.commons.io.base64.Base64Encoder;
import com.mucommander.commons.io.base64.Base64InputStream;
import com.mucommander.commons.io.base64.Base64OutputStream;
import com.mucommander.commons.io.base64.Base64Table;
import com.mucommander.commons.io.bom.BOM;
import com.mucommander.commons.io.bom.BOMConstants;
import com.mucommander.commons.io.bom.BOMInputStream;
import com.mucommander.commons.io.bom.BOMReader;
import com.mucommander.commons.io.bom.BOMWriter;
import com.mucommander.commons.io.security.Adler32MessageDigest;
import com.mucommander.commons.io.security.CRC32MessageDigest;
import com.mucommander.commons.runtime.OsFamily;
import com.mucommander.command.AssociationBuilder;
import com.mucommander.command.AssociationReader;
import com.mucommander.command.AssociationWriter;
import com.mucommander.command.Command;
import com.mucommander.command.CommandBuilder;
import com.mucommander.command.CommandManager;
import com.mucommander.command.CommandReader;
import com.mucommander.command.CommandType;
import com.mucommander.job.FileCollisionChecker;
import com.mucommander.job.impl.CopyJob;
import com.mucommander.job.impl.DeleteJob;
import com.mucommander.job.impl.MkdirJob;
import com.mucommander.job.impl.MoveJob;
import com.mucommander.ui.dialog.file.FileCollisionDialog;
import com.mucommander.job.FileJobAction;
import com.mucommander.job.FileJobState;
import com.mucommander.job.JobProgress;
import com.mucommander.text.CustomDateFormat;
import com.mucommander.text.DurationFormat;
import com.mucommander.text.SizeFormat;

/**
 * Harness that captures reference outputs from the original Java muCommander (stage 0.3).
 *
 * Usage:
 *   Fixtures <docs/fixtures dir> core
 *   Fixtures <docs/fixtures dir> conf
 *   Fixtures <docs/fixtures dir> localization <locale-tag>
 *
 * The JVM locale for the localization mode is set by scripts/gen-fixtures.sh via
 * -Duser.language and -Duser.country, because TranslationServiceProvider reads Locale.getDefault().
 */
public final class Fixtures {

    private Fixtures() {}

    public static void main(String[] args) throws Exception {
        if (args.length < 2) {
            throw new IllegalArgumentException("usage: Fixtures <docs/fixtures> <core|conf|localization> [locale]");
        }
        Path fixtures = Paths.get(args[0]).toAbsolutePath().normalize();
        switch (args[1]) {
            case "core" -> generateCore(fixtures);
            case "conf" -> generateConf(fixtures.resolve("conf"));
            case "prefs" -> generatePrefs(fixtures.resolve("prefs"));
            case "io" -> generateIo(fixtures.resolve("io"));
            case "url" -> generateUrl(fixtures.resolve("url"));
            case "file" -> generateFile(fixtures.resolve("file"));
            case "factory" -> generateFactory(fixtures.resolve("factory"));
            case "local" -> generateLocal(fixtures.resolve("local"));
            case "archive" -> generateArchive(fixtures.resolve("archives"));
            case "ops" -> generateOps(fixtures.resolve("ops"));
            case "prefs-folder" -> {
                if (args.length < 3) {
                    throw new IllegalArgumentException("prefs-folder mode requires a case id");
                }
                System.out.println(prefsFolderRow(fixtures.resolve("prefs/folders.tsv"), args[2]));
            }
            case "util" -> generateUtil(fixtures.resolve("util"));
            case "command" -> generateCommand(fixtures.resolve("command"));
            case "process" -> generateProcess(fixtures.resolve("process"));
            case "encoding" -> generateEncoding(fixtures.resolve("encoding"));
            case "job" -> generateJob(fixtures.resolve("job"));
            case "text" -> generateText(fixtures.resolve("text"));
            case "location" -> generateLocation(fixtures.resolve("core"));
            case "oslinux" -> generateOsLinux(fixtures.resolve("os-linux"));
            case "oslinux-probe" -> osLinuxProbe();
            case "oslinux-trash" -> osLinuxTrashProbe();
            case "osmacos" -> generateOsMacos(fixtures.resolve("os-macos"));
            case "osmacos-adapter" -> osMacosAdapterProbe();
            case "osmacos-openwith" -> osMacosOpenWithProbe(osMacosArg(args, 2));
            case "osmacos-trash" -> osMacosTrashProbe(osMacosArg(args, 2));
            case "osmacos-comment" -> osMacosCommentProbe();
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

    // ---------------------------------------------------------------- local

    private static void generateLocal(Path dir) throws Exception {
        Path treeSpec = dir.getParent().resolve("listing/tree.tsv");
        List<TreeRow> tree = readTree(treeSpec);
        Path temp = Files.createTempDirectory("mc-fixtures-local-");
        try {
            Path root = Files.createDirectory(temp.resolve("root"));
            buildTree(root, tree);
            writeLocalFixture(dir.resolve("local.tsv"), root, tree);
            writeLocalPermissionsOps(dir.resolve("permissions_ops.tsv"), temp);
        } finally {
            deleteRecursively(temp);
        }
    }

    // ----------------------------------------------------------------- ops

    /** Операции дерева (этап 4.9): каждый случай выполняется на свежем дереве. */
    private static void generateOps(Path dir) throws Exception {
        Files.createDirectories(dir);
        writeOps(dir.resolve("operations.tsv"));
        writeCanonicalMissing(dir.resolve("canonical_missing.tsv"));
    }

    private static void buildOpsTree(Path root) throws Exception {
        Files.createDirectories(root.resolve("dir/sub"));
        Files.createDirectories(root.resolve("dir/empty"));
        Files.createDirectories(root.resolve("other"));
        Files.writeString(root.resolve("dir/a.txt"), "alpha");
        Files.writeString(root.resolve("dir/sub/b.txt"), "beta");
        Files.writeString(root.resolve("file.txt"), "file");
        Files.writeString(root.resolve("existing.txt"), "old-content");
        Files.createSymbolicLink(root.resolve("dir/link"), Paths.get("a.txt"));
        Files.createSymbolicLink(root.resolve("dl"), Paths.get("dir"));
    }

    private static String snapshot(Path root) throws Exception {
        List<String> entries = new ArrayList<>();
        try (var stream = Files.walk(root)) {
            for (Path path : stream.toList()) {
                if (path.equals(root)) {
                    continue;
                }
                String rel = root.relativize(path).toString();
                if (Files.isSymbolicLink(path)) {
                    entries.add(rel + "@" + Files.readSymbolicLink(path));
                } else if (Files.isDirectory(path)) {
                    entries.add(rel + "/");
                } else {
                    entries.add(rel + "=" + Files.readString(path));
                }
            }
        }
        entries.sort(Comparator.naturalOrder());
        return String.join(";", entries);
    }

    private static void writeOps(Path out) throws Exception {
        String[][] cases = {
            {"copy_file", "copy", "file.txt", "new.txt"},
            {"copy_overwrite", "copy", "file.txt", "existing.txt"},
            {"copy_dir", "copy", "dir", "copy"},
            {"copy_symlink", "copy", "dir/link", "link-copy"},
            {"copy_same", "copy", "file.txt", "file.txt"},
            {"copy_into_self", "copy", "dir", "dir/sub/inner"},
            {"copy_into_self_via_link", "copy", "dir", "dl/inner"},
            {"copy_missing", "copy", "nope", "x"},
            {"copy_dir_onto_dir", "copy", "dir", "other"},
            {"move_file", "move", "file.txt", "moved.txt"},
            {"move_overwrite", "move", "file.txt", "existing.txt"},
            {"move_dir", "move", "dir", "moved"},
            {"move_symlink", "move", "dir/link", "moved-link"},
            {"move_same", "move", "file.txt", "file.txt"},
            {"move_into_self", "move", "dir", "dir/sub/inner"},
            {"move_missing", "move", "nope", "x"},
            {"delete_file", "delete", "file.txt", "-"},
            {"delete_dir", "delete", "dir", "-"},
            {"delete_symlink_to_dir", "delete", "dl", "-"},
            {"delete_symlink", "delete", "dir/link", "-"},
            {"delete_missing", "delete", "nope", "-"},
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: AbstractFile.copyTo/moveTo/deleteRecursively effects on a tree");
        lines.add(sourceHeader("AbstractFile.copyTo, moveTo, deleteRecursively (LocalFile)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# status: ok, FileTransferError name or err; tree: rel=content | rel/ | rel@target");
        lines.add("case_id\top\tsource\tdest\tstatus\ttree");
        for (String[] c : cases) {
            Path temp = Files.createTempDirectory("mc-fixtures-ops-").toRealPath();
            try {
                buildOpsTree(temp);
                String status = "ok";
                try {
                    AbstractFile source = FileFactory.getFile(temp.resolve(c[2]).toString(), true);
                    if ("delete".equals(c[1])) {
                        source.deleteRecursively();
                    } else {
                        AbstractFile dest = FileFactory.getFile(temp.resolve(c[3]).toString(), true);
                        if ("copy".equals(c[1])) {
                            source.copyTo(dest);
                        } else {
                            source.moveTo(dest);
                        }
                    }
                } catch (com.mucommander.commons.io.FileTransferException e) {
                    status = e.getReason().name();
                } catch (java.io.IOException e) {
                    status = "err";
                }
                lines.add(String.join("\t", c[0], c[1], c[2], c[3], status, snapshot(temp)));
            } finally {
                deleteRecursively(temp);
            }
        }
        writeLines(out, lines);
    }

    private static void writeCanonicalMissing(Path out) throws Exception {
        String[] inputs = {
            "dir/a.txt", "dl", "dl/a.txt", "dl/new", "dl/sub/x/y", "dl/empty/new",
            "nope", "nope/deeper", "dir/link/child", "other/new",
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: LocalFile.getCanonicalPath, including paths that do not exist");
        lines.add(sourceHeader("LocalFile.getCanonicalPath"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("path\tcanonical_path");
        Path temp = Files.createTempDirectory("mc-fixtures-canonical-").toRealPath();
        try {
            buildOpsTree(temp);
            for (String input : inputs) {
                AbstractFile file = FileFactory.getFile(temp.resolve(input).toString(), true);
                lines.add(input + "\t" + normalizeLocalPath(file.getCanonicalPath(), temp));
            }
        } finally {
            deleteRecursively(temp);
        }
        writeLines(out, lines);
    }

    private static String normalizeLocalPath(String value, Path root) throws Exception {
        String out = value;
        // Длинные пути заменяются первыми, чтобы префикс не портил совпадение.
        out = out.replace(root.toRealPath().toString(), "<ROOT>");
        out = out.replace(root.toAbsolutePath().toString(), "<ROOT>");
        Path parent = root.getParent();
        if (parent != null) {
            out = out.replace(parent.toRealPath().toString(), "<TMP>");
            out = out.replace(parent.toAbsolutePath().toString(), "<TMP>");
        }
        return out;
    }

    private static void writeLocalFixture(Path out, Path root, List<TreeRow> tree) throws Exception {
        List<String> relPaths = new ArrayList<>();
        for (TreeRow row : tree) {
            relPaths.add(row.path);
        }
        relPaths.sort(Comparator.naturalOrder());

        List<String> lines = new ArrayList<>();
        lines.add("# fixture: LocalFile attributes and methods");
        lines.add(sourceHeader("LocalFile (protocol/local) over listing/tree.tsv"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# input: listing/tree.tsv, дерево строится в <TMP>/root");
        lines.add("# columns: path name absolute_path absolute_path_no_append canonical_path separator "
                + "is_root is_browsable is_archive is_system can_read is_hidden is_directory is_symlink "
                + "perm_int perm_mask perms changeable_mask exists parent_absolute root_url");
        lines.add(String.join("\t", "path", "name", "absolute_path", "absolute_path_no_append",
                "canonical_path", "separator", "is_root", "is_browsable", "is_archive", "is_system",
                "can_read", "is_hidden", "is_directory", "is_symlink", "perm_int", "perm_mask",
                "perms", "changeable_mask", "exists", "parent_absolute", "root_url"));

        List<String> cases = new ArrayList<>();
        cases.add(".");
        cases.addAll(relPaths);
        for (String rel : cases) {
            Path abs = ".".equals(rel) ? root : root.resolve(rel);
            AbstractFile file = FileFactory.getFile(abs.toString());
            FilePermissions permissions = file.getPermissions();
            AbstractFile parent = file.getParent();
            String parentPath = parent == null
                    ? "-"
                    : normalizeLocalPath(parent.getAbsolutePath(), root);
            String rootUrl = file.getRoot().getURL().toString(false, false);
            lines.add(String.join("\t",
                    escapeField(rel),
                    escapeField(file.getName()),
                    escapeField(normalizeLocalPath(file.getAbsolutePath(), root)),
                    escapeField(normalizeLocalPath(file.getAbsolutePath(false), root)),
                    escapeField(normalizeLocalPath(file.getCanonicalPath(), root)),
                    escapeField(file.getSeparator()),
                    flag(file.isRoot()),
                    flag(file.isBrowsable()),
                    flag(file.isArchive()),
                    flag(file.isSystem()),
                    flag(file.canRead()),
                    flag(file.isHidden()),
                    flag(file.isDirectory()),
                    flag(file.isSymlink()),
                    octal4(permissions.getIntValue()),
                    octal4(permissions.getMask().getIntValue()),
                    escapeField(file.getPermissionsString()),
                    octal4(file.getChangeablePermissions().getIntValue()),
                    flag(file.exists()),
                    escapeField(parentPath),
                    escapeField(rootUrl)));
        }
        writeLines(out, lines);
    }

    private static void writeLocalPermissionsOps(Path out, Path temp) throws Exception {
        Path file = temp.resolve("perm-ops.txt");
        Files.writeString(file, "x", StandardCharsets.UTF_8);
        AbstractFile local = FileFactory.getFile(file.toString());
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: LocalFile.changePermission effects on POSIX mode");
        lines.add(sourceHeader("LocalFile.changePermission (File.setReadable/setWritable/setExecutable)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id access type enabled status mode");
        lines.add(String.join("\t", "case_id", "access", "type", "enabled", "status", "mode"));
        String[][] cases = {
                {"write_off", "USER", "WRITE", "0"},
                {"write_on", "USER", "WRITE", "1"},
                {"read_off", "USER", "READ", "0"},
                {"read_on", "USER", "READ", "1"},
                {"exec_on", "USER", "EXECUTE", "1"},
                {"exec_off", "USER", "EXECUTE", "0"},
                {"group_write_on", "GROUP", "WRITE", "1"},
                {"other_write_on", "OTHER", "WRITE", "1"},
        };
        for (String[] c : cases) {
            Files.setPosixFilePermissions(file, PosixFilePermissions.fromString("rw-r--r--"));
            String status;
            try {
                local.changePermission(PermissionAccess.valueOf(c[1]),
                        PermissionType.valueOf(c[2]), "1".equals(c[3]));
                status = "ok";
            } catch (IOException e) {
                status = "err";
            }
            int mode = (Integer) Files.getAttribute(file, "unix:mode") & 0777;
            lines.add(String.join("\t", c[0], c[1], c[2], c[3], status, octal4(mode)));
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

    // ------------------------------------------------------------------ url

    private static void generateUrl(Path dir) throws Exception {
        writeUrlFixture(dir.resolve("cases.tsv"), dir.resolve("urls.tsv"));
        writeUrlCodec(dir.resolve("codec_cases.tsv"), dir.resolve("codec.tsv"));
    }

    private static String field(String value) {
        if (value == null) {
            return "-";
        }
        if (value.isEmpty()) {
            return "<empty>";
        }
        return escapeField(value);
    }

    private static void writeUrlFixture(Path casesFile, Path out) throws Exception {
        List<String[]> rows = readTsv(casesFile);
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: FileURL.getFileURL parsing and derived values");
        lines.add(sourceHeader("FileURL, FileURL.getParent/getRealm, SchemeHandler"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# input: url/cases.tsv; generated with -Duser.home=/home/fixture on a Unix JVM");
        lines.add("# columns: case_id input status scheme host port path filename query login password auth "
                + "standard_port path_separator guest_login guest_password to_string to_string_credentials "
                + "to_string_masked parent realm");
        lines.add("# (null -> -, empty -> <empty>, escaped: \\\\, \\t, \\n, \\r; err rows have 3 columns)");
        lines.add(String.join("\t",
                "case_id", "input", "status", "scheme", "host", "port", "path", "filename", "query",
                "login", "password", "auth", "standard_port", "path_separator", "guest_login",
                "guest_password", "to_string", "to_string_credentials", "to_string_masked", "parent", "realm"));
        for (String[] cols : rows) {
            if (cols.length != 2) {
                throw new IllegalStateException("url/cases.tsv: expected 2 columns, got " + cols.length);
            }
            String caseId = cols[0];
            String location = cols[1];
            String inputField = field(location);
            try {
                FileURL url = FileURL.getFileURL(location);
                Credentials guest = url.getGuestCredentials();
                FileURL parent = url.getParent();
                FileURL realm = url.getRealm();
                lines.add(String.join("\t",
                        caseId,
                        inputField,
                        "ok",
                        field(url.getScheme()),
                        field(url.getHost()),
                        Integer.toString(url.getPort()),
                        field(url.getPath()),
                        field(url.getFilename()),
                        field(url.getQuery()),
                        field(url.getLogin()),
                        field(url.getPassword()),
                        url.getAuthenticationType().name(),
                        Integer.toString(url.getStandardPort()),
                        field(url.getPathSeparator()),
                        field(guest == null ? null : guest.getLogin()),
                        field(guest == null ? null : guest.getPassword()),
                        field(url.toString(false, false)),
                        field(url.toString(true, false)),
                        field(url.toString(true, true)),
                        parent == null ? "-" : field(parent.toString(false, false)),
                        field(realm.toString(false, false))));
            } catch (MalformedURLException e) {
                lines.add(String.join("\t", caseId, inputField, "err"));
            }
        }
        writeLines(out, lines);
    }

    private static void writeUrlCodec(Path casesFile, Path out) throws Exception {
        List<String[]> rows = readTsv(casesFile);
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: java.net.URLEncoder/URLDecoder UTF-8 results");
        lines.add(sourceHeader("java.net.URLEncoder.encode / java.net.URLDecoder.decode"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# input: url/codec_cases.tsv");
        lines.add("# columns: case_id operation input status result (<empty> = empty string, escaped: \\\\, \\t, \\n, \\r)");
        lines.add(String.join("\t", "case_id", "operation", "input", "status", "result"));
        for (String[] cols : rows) {
            if (cols.length != 3) {
                throw new IllegalStateException("url/codec_cases.tsv: expected 3 columns, got " + cols.length);
            }
            String input = "<empty>".equals(cols[2]) ? "" : cols[2];
            String status = "ok";
            String result;
            try {
                result = "encode".equals(cols[1])
                        ? URLEncoder.encode(input, "UTF-8")
                        : URLDecoder.decode(input, "UTF-8");
            } catch (IllegalArgumentException e) {
                status = "err";
                result = "";
            }
            lines.add(String.join("\t", cols[0], cols[1], field(input), status, field(result)));
        }
        writeLines(out, lines);
    }


    // ------------------------------------------------------------ file

    private static AbstractFile fixtureFile(String location, String props) throws Exception {
        FileURL url = FileURL.getFileURL(location);
        if (props != null && !"-".equals(props)) {
            for (String pair : props.split(",")) {
                int eq = pair.indexOf('=');
                if (eq <= 0) {
                    throw new IllegalStateException("bad property spec: " + props);
                }
                url.setProperty(pair.substring(0, eq), pair.substring(eq + 1));
            }
        }
        return new DummyFile(url);
    }

    private static String signOf(int value) {
        return Integer.toString(Integer.signum(value));
    }

    private static void generateFile(Path dir) throws Exception {
        List<String[]> rows = readTsv(dir.resolve("cases.tsv"));
        List<String> methods = new ArrayList<>();
        methods.add("# fixture: AbstractFile defaults over DummyFile(FileURL)");
        methods.add(sourceHeader("DummyFile/AbstractFile: name, extension, paths, hidden, root, toString, hashCode"));
        methods.add("# regenerated_by: scripts/gen-fixtures.sh");
        methods.add("# columns: case_id input props name extension base_name name_without_extension absolute_path "
                + "canonical_path path absolute_path_append absolute_path_no_append canonical_path_append "
                + "canonical_path_no_append separator hidden can_read is_root is_browsable to_string hash_code");
        methods.add(String.join("\t", "case_id", "input", "props", "name", "extension", "base_name",
                "name_without_extension", "absolute_path", "canonical_path", "path",
                "absolute_path_append", "absolute_path_no_append", "canonical_path_append",
                "canonical_path_no_append", "separator", "hidden", "can_read", "is_root",
                "is_browsable", "to_string", "hash_code"));

        List<String> pairs = new ArrayList<>();
        pairs.add("# fixture: AbstractFile equals/equalsCanonical/hashCode/Java String.compareTo order");
        pairs.add(sourceHeader("AbstractFile equals, equalsCanonical, hashCode; String.compareTo order"));
        pairs.add("# regenerated_by: scripts/gen-fixtures.sh");
        pairs.add("# columns: case_id left right left_props right_props equals equals_canonical hash_equal "
                + "compare_names compare_absolute compare_canonical");
        pairs.add(String.join("\t", "case_id", "left", "right", "left_props", "right_props", "equals",
                "equals_canonical", "hash_equal", "compare_names", "compare_absolute", "compare_canonical"));

        List<String> extensions = new ArrayList<>();
        extensions.add("# fixture: AbstractFile.getExtension(String)");
        extensions.add(sourceHeader("AbstractFile.getExtension(String)"));
        extensions.add("# regenerated_by: scripts/gen-fixtures.sh");
        extensions.add("# columns: case_id filename extension");
        extensions.add(String.join("\t", "case_id", "filename", "extension"));

        for (String[] cols : rows) {
            if (cols.length != 5) {
                throw new IllegalStateException("file/cases.tsv: expected 5 columns, got " + cols.length);
            }
            String caseId = cols[0];
            String kind = cols[1];
            switch (kind) {
                case "file" -> {
                    AbstractFile file = fixtureFile(cols[2], cols[4]);
                    methods.add(String.join("\t",
                            caseId,
                            field(cols[2]),
                            field(cols[4]),
                            field(file.getName()),
                            field(file.getExtension()),
                            field(file.getBaseName()),
                            field(file.getNameWithoutExtension()),
                            field(file.getAbsolutePath()),
                            field(file.getCanonicalPath()),
                            field(file.getPath()),
                            field(file.getAbsolutePath(true)),
                            field(file.getAbsolutePath(false)),
                            field(file.getCanonicalPath(true)),
                            field(file.getCanonicalPath(false)),
                            field(file.getSeparator()),
                            file.isHidden() ? "1" : "0",
                            file.canRead() ? "1" : "0",
                            file.isRoot() ? "1" : "0",
                            file.isBrowsable() ? "1" : "0",
                            field(file.toString()),
                            Integer.toString(file.hashCode())));
                }
                case "pair" -> {
                    String[] props = cols[4].split(";", -1);
                    if (props.length != 2) {
                        throw new IllegalStateException("bad pair props: " + cols[4]);
                    }
                    AbstractFile left = fixtureFile(cols[2], props[0]);
                    AbstractFile right = fixtureFile(cols[3], props[1]);
                    boolean hashEqual = left.hashCode() == right.hashCode();
                    pairs.add(String.join("\t",
                            caseId,
                            field(cols[2]),
                            field(cols[3]),
                            field(props[0]),
                            field(props[1]),
                            left.equals(right) ? "1" : "0",
                            left.equalsCanonical(right) ? "1" : "0",
                            hashEqual ? "1" : "0",
                            signOf(left.getName().compareTo(right.getName())),
                            signOf(left.getAbsolutePath().compareTo(right.getAbsolutePath())),
                            signOf(left.getCanonicalPath().compareTo(right.getCanonicalPath()))));
                }
                case "extension" -> {
                    String filename = "<empty>".equals(cols[2]) ? "" : cols[2];
                    extensions.add(String.join("\t",
                            caseId,
                            field(filename),
                            field(AbstractFile.getExtension(filename))));
                }
                default -> throw new IllegalStateException("unknown file case kind: " + kind);
            }
        }
        writeLines(dir.resolve("methods.tsv"), methods);
        writeLines(dir.resolve("pairs.tsv"), pairs);
        writeLines(dir.resolve("extensions.tsv"), extensions);
        writePermissionsFixtures(dir);
        writeAttributesFixtures(dir);
    }

    private static void writePermissionsFixtures(Path dir) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: PermissionBits/FilePermissions and AbstractFile.getPermissionsString");
        lines.add(sourceHeader("PermissionBits, SimpleFilePermissions, AbstractFile.getPermissionsString"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# bit order in 'bits': PermissionAccess.values() (OTHER,GROUP,USER) x PermissionType.values() (EXECUTE,WRITE,READ)");
        lines.add("# columns: case_id permissions mask kind int_value mask_int_value bits permissions_string");
        lines.add(String.join("\t", "case_id", "permissions", "mask", "kind", "int_value",
                "mask_int_value", "bits", "permissions_string"));
        for (int permissions = 0; permissions <= 0777; permissions++) {
            addPermissionRow(lines, String.format(Locale.ROOT, "full_%04o", permissions),
                    permissions, 0777, "file");
        }
        int[] masks = {0000, 0700, 0200, 0400, 0070, 0007, 0600, 0444, 0707};
        int[] perms = {
            0000, 0777, 0755, 0644, 0700, 0200, 0400, 0100,
            0007, 0070, 0600, 0444, 0111, 0222, 0333, 0555,
        };
        for (int mask : masks) {
            for (int permissions : perms) {
                addPermissionRow(lines,
                        String.format(Locale.ROOT, "mask_%04o_p_%04o", mask, permissions),
                        permissions, mask, "file");
            }
        }
        int[] kindPerms = {0000, 0644, 0755, 0777};
        int[] kindMasks = {0000, 0700, 0777, 0200};
        for (String kind : new String[]{"dir", "symlink"}) {
            for (int mask : kindMasks) {
                for (int permissions : kindPerms) {
                    addPermissionRow(lines,
                            String.format(Locale.ROOT, "kind_%s_m_%04o_p_%04o",
                                    kind, mask, permissions),
                            permissions, mask, kind);
                }
            }
        }
        writeLines(dir.resolve("permissions.tsv"), lines);

        int[][] padCases = {
            {0755, 0777, 0644, 0777},
            {0700, 0000, 0644, 0777},
            {0777, 0700, 0644, 0777},
            {0600, 0200, 0644, 0777},
            {0755, 0777, 0755, 0700},
            {0755, 0400, 0600, 0700},
            {0777, 0400, 0000, 0777},
            {0000, 0777, 0755, 0777},
            {0444, 0200, 0755, 0777},
            {0777, 0700, 0755, 0700},
        };
        List<String> padLines = new ArrayList<>();
        padLines.add("# fixture: SimpleFilePermissions.padPermissions");
        padLines.add(sourceHeader("SimpleFilePermissions.padPermissions"));
        padLines.add("# regenerated_by: scripts/gen-fixtures.sh");
        padLines.add("# columns: case_id source_permissions source_mask default_permissions default_mask "
                + "padded_int padded_mask int_overload");
        padLines.add(String.join("\t", "case_id", "source_permissions", "source_mask",
                "default_permissions", "default_mask", "padded_int", "padded_mask",
                "int_overload"));
        for (int i = 0; i < padCases.length; i++) {
            int[] c = padCases[i];
            FilePermissions source = new SimpleFilePermissions(c[0], c[1]);
            FilePermissions defaults = new SimpleFilePermissions(c[2], c[3]);
            FilePermissions padded = SimpleFilePermissions.padPermissions(source, defaults);
            int overload = SimpleFilePermissions.padPermissions(c[0], c[1], c[2]);
            padLines.add(String.join("\t",
                    String.format(Locale.ROOT, "pad_%02d", i),
                    octal4(c[0]), octal4(c[1]), octal4(c[2]), octal4(c[3]),
                    Integer.toString(padded.getIntValue()),
                    Integer.toString(padded.getMask().getIntValue()),
                    Integer.toString(overload)));
        }
        writeLines(dir.resolve("pad_permissions.tsv"), padLines);
    }

    private static void addPermissionRow(List<String> lines, String caseId, int permissions,
            int mask, String kind) throws Exception {
        FilePermissions filePermissions = new SimpleFilePermissions(permissions, mask);
        PermissionProbeFile probe = new PermissionProbeFile(filePermissions,
                "dir".equals(kind), "symlink".equals(kind));
        StringBuilder bits = new StringBuilder();
        for (PermissionAccess access : PermissionAccess.values()) {
            for (PermissionType type : PermissionType.values()) {
                bits.append(filePermissions.getBitValue(access, type) ? '1' : '0');
            }
        }
        lines.add(String.join("\t",
                caseId,
                octal4(permissions),
                octal4(mask),
                kind,
                Integer.toString(filePermissions.getIntValue()),
                Integer.toString(filePermissions.getMask().getIntValue()),
                bits.toString(),
                probe.getPermissionsString()));
    }

    private static void writeAttributesFixtures(Path dir) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: SimpleFileAttributes defaults, setters and constructor from AbstractFile");
        lines.add(sourceHeader("SimpleFileAttributes"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id path exists date size directory permissions permissions_mask "
                + "owner group symlink");
        lines.add(String.join("\t", "case_id", "path", "exists", "date", "size", "directory",
                "permissions", "permissions_mask", "owner", "group", "symlink"));

        appendSimpleAttributesRow(lines, "default", new SimpleFileAttributes());

        SimpleFileAttributes setters = new SimpleFileAttributes();
        setters.setPath("/tmp/файл.txt");
        setters.setExists(true);
        setters.setDate(1700000000123L);
        setters.setSize(12345);
        setters.setDirectory(true);
        setters.setPermissions(new SimpleFilePermissions(0750, 0777));
        setters.setOwner("alice");
        setters.setGroup("staff");
        setters.setSymlink(true);
        appendSimpleAttributesRow(lines, "setters", setters);

        appendSimpleAttributesRow(lines, "from_file", new SimpleFileAttributes(new AttributesProbeFile()));

        SimpleFileAttributes cleared = new SimpleFileAttributes();
        cleared.setPath(null);
        cleared.setPermissions(null);
        cleared.setOwner(null);
        cleared.setGroup(null);
        cleared.setSymlink(false);
        appendSimpleAttributesRow(lines, "cleared", cleared);
        writeLines(dir.resolve("attributes.tsv"), lines);

        List<String> syncedLines = new ArrayList<>();
        syncedLines.add("# fixture: SyncedFileAttributes lazy update, ttl and manual setters");
        syncedLines.add(sourceHeader("SyncedFileAttributes"));
        syncedLines.add("# regenerated_by: scripts/gen-fixtures.sh");
        syncedLines.add("# columns: case_id update_count path exists date size directory permissions "
                + "permissions_mask owner group symlink seen_path ttl has_expired expiration_is_max "
                + "symlink_before_getter");
        syncedLines.add(String.join("\t", "case_id", "update_count", "path", "exists", "date",
                "size", "directory", "permissions", "permissions_mask", "owner", "group", "symlink",
                "seen_path", "ttl", "has_expired", "expiration_is_max", "symlink_before_getter"));

        SyncedProbe nowTrue = new SyncedProbe(10000, true);
        appendSyncedRow(syncedLines, "initial_update_now_true", nowTrue, "-");

        SyncedProbe initialNoUpdate = new SyncedProbe(10000, false);
        appendSyncedRow(syncedLines, "initial_no_update", initialNoUpdate, "-");

        SyncedProbe lazy = new SyncedProbe(10000, false);
        lazy.setExpirationDate(0);
        boolean symlinkBeforeGet = lazy.isSymlink();
        lazy.getPath();
        appendSyncedRow(syncedLines, "lazy_expired_getter", lazy,
                symlinkBeforeGet ? "1" : "0");

        SyncedProbe ttlDisabled = new SyncedProbe(-1, false);
        appendSyncedRow(syncedLines, "ttl_disabled_initial", ttlDisabled, "-");

        SyncedProbe ttlDisabledExpiredDate = new SyncedProbe(-1, false);
        ttlDisabledExpiredDate.setExpirationDate(0);
        ttlDisabledExpiredDate.getPath();
        appendSyncedRow(syncedLines, "ttl_disabled_expired_date", ttlDisabledExpiredDate, "-");

        SyncedProbe ttlReenabled = new SyncedProbe(-1, false);
        ttlReenabled.setExpirationDate(0);
        ttlReenabled.setTtl(10000);
        ttlReenabled.setExpirationDate(0);
        ttlReenabled.getPath();
        appendSyncedRow(syncedLines, "set_ttl_reenables_update", ttlReenabled, "-");

        SyncedProbe ttlReset = new SyncedProbe(10000, false);
        ttlReset.setTtl(-1);
        appendSyncedRow(syncedLines, "set_ttl_negative_resets_expiration", ttlReset, "-");

        SyncedProbe manualUpdate = new SyncedProbe(10000, false);
        manualUpdate.setExpirationDate(0);
        manualUpdate.updateAttributes();
        manualUpdate.getPath();
        appendSyncedRow(syncedLines, "manual_update_attributes", manualUpdate, "-");

        SyncedProbe manualSetter = new SyncedProbe(10000, false);
        manualSetter.setExpirationDate(0);
        manualSetter.setPath("manual");
        manualSetter.getPath();
        appendSyncedRow(syncedLines, "manual_setter_does_not_refresh", manualSetter, "-");

        SyncedProbe manualExpiration = new SyncedProbe(10000, false);
        manualExpiration.setExpirationDate(0);
        manualExpiration.updateExpirationDate();
        appendSyncedRow(syncedLines, "update_expiration_date", manualExpiration, "-");

        SyncedProbe manualSetters = new SyncedProbe(10000, false);
        manualSetters.setPath("ms");
        manualSetters.setExists(false);
        manualSetters.setDate(5);
        manualSetters.setSize(6);
        manualSetters.setDirectory(true);
        manualSetters.setPermissions(new SimpleFilePermissions(0600, 0700));
        manualSetters.setOwner("o");
        manualSetters.setGroup("g");
        manualSetters.setSymlink(true);
        appendSyncedRow(syncedLines, "manual_setters", manualSetters, "-");

        writeLines(dir.resolve("synced_attributes.tsv"), syncedLines);
    }

    private static void appendSimpleAttributesRow(List<String> lines, String caseId,
            FileAttributes attributes) {
        FilePermissions permissions = attributes.getPermissions();
        lines.add(String.join("\t",
                caseId,
                field(attributes.getPath()),
                attributes.exists() ? "1" : "0",
                Long.toString(attributes.getDate()),
                Long.toString(attributes.getSize()),
                attributes.isDirectory() ? "1" : "0",
                permissions == null ? "-" : octal4(permissions.getIntValue()),
                permissions == null ? "-" : octal4(permissions.getMask().getIntValue()),
                field(attributes.getOwner()),
                field(attributes.getGroup()),
                attributes.isSymlink() ? "1" : "0"));
    }

    private static void appendSyncedRow(List<String> lines, String caseId, SyncedProbe probe,
            String symlinkBeforeGetter) {
        FilePermissions permissions = probe.getPermissions();
        lines.add(String.join("\t",
                caseId,
                Integer.toString(probe.updateCount),
                field(probe.getPath()),
                probe.exists() ? "1" : "0",
                Long.toString(probe.getDate()),
                Long.toString(probe.getSize()),
                probe.isDirectory() ? "1" : "0",
                permissions == null ? "-" : octal4(permissions.getIntValue()),
                permissions == null ? "-" : octal4(permissions.getMask().getIntValue()),
                field(probe.getOwner()),
                field(probe.getGroup()),
                probe.isSymlink() ? "1" : "0",
                field(probe.seenPathDuringUpdate),
                Long.toString(probe.getTtl()),
                probe.hasExpired() ? "1" : "0",
                probe.getExpirationDate() == Long.MAX_VALUE ? "1" : "0",
                symlinkBeforeGetter));
    }

    private static final class PermissionProbeFile extends DummyFile {
        private final FilePermissions permissions;
        private final boolean directory;
        private final boolean symlink;

        PermissionProbeFile(FilePermissions permissions, boolean directory, boolean symlink)
                throws MalformedURLException {
            super(FileURL.getFileURL("file:///probe"));
            this.permissions = permissions;
            this.directory = directory;
            this.symlink = symlink;
        }

        @Override
        public FilePermissions getPermissions() {
            return permissions;
        }

        @Override
        public boolean isDirectory() {
            return directory;
        }

        @Override
        public boolean isSymlink() {
            return symlink;
        }
    }

    private static final class AttributesProbeFile extends DummyFile {
        AttributesProbeFile() throws MalformedURLException {
            super(FileURL.getFileURL("http://host/probe/file.txt"));
        }

        @Override
        public boolean exists() {
            return true;
        }

        @Override
        public long getDate() {
            return 1700000000123L;
        }

        @Override
        public long getSize() {
            return 7;
        }

        @Override
        public boolean isDirectory() {
            return false;
        }

        @Override
        public FilePermissions getPermissions() {
            return new SimpleFilePermissions(0750, 0770);
        }

        @Override
        public String getOwner() {
            return "owner-имя";
        }

        @Override
        public String getGroup() {
            return "group";
        }

        @Override
        public boolean isSymlink() {
            return true;
        }
    }

    private static final class SyncedProbe extends SyncedFileAttributes {
        int updateCount;
        String seenPathDuringUpdate;

        SyncedProbe(long ttl, boolean updateNow) {
            super(ttl, updateNow);
        }

        @Override
        public void updateAttributes() {
            updateCount++;
            seenPathDuringUpdate = getPath();
            setPath("updated/path");
            setExists(true);
            setDate(1700000000000L);
            setSize(42);
            setDirectory(true);
            setPermissions(new SimpleFilePermissions(0750, 0770));
            setOwner("alice");
            setGroup("staff");
            setSymlink(true);
        }
    }

    // ----------------------------------------------------------- factory

    private static AbstractFile dummyFile(String location) {
        try {
            return new DummyFile(FileURL.getFileURL(location));
        } catch (MalformedURLException e) {
            throw new IllegalStateException(e);
        }
    }

    private static String flag(boolean value) {
        return value ? "1" : "0";
    }

    private static boolean hasProtocol(String expected) {
        java.util.Iterator<String> iterator = FileFactory.protocols();
        while (iterator.hasNext()) {
            if (iterator.next().equals(expected)) {
                return true;
            }
        }
        return false;
    }

    private static void generateFactory(Path dir) throws Exception {
        writeCredentialsFixture(dir.resolve("credentials.tsv"));
        writeAuthExceptionFixture(dir.resolve("auth_exception.tsv"));
        writeProxyFixture(dir.resolve("proxy.tsv"));
        writeCachedFixtures(dir.resolve("cached.tsv"), dir.resolve("cached_recursion.tsv"));
        writeFileFactoryFixture(dir.resolve("file_factory.tsv"));
    }

    private static void writeCredentialsFixture(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: Credentials fields, masked password, equality and hashCode");
        lines.add(sourceHeader("Credentials"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id kind a_login a_password b_login b_password masked empty hash_code "
                + "equals equals_password_sensitive hash_equal to_string");
        lines.add(String.join("\t", "case_id", "kind", "a_login", "a_password", "b_login", "b_password",
                "masked", "empty", "hash_code", "equals", "equals_password_sensitive", "hash_equal", "to_string"));

        String[][] singles = {
            {"plain", "user", "secret"},
            {"empty", "", ""},
            {"login_only", "user", ""},
            {"password_only", "", "secret"},
            {"cyrillic", "пользователь", "пароль"},
            {"emoji", "user", "😀x"},
            {"line_terminators", "user", "a\nb\u2028c\r\nd\u0085e"},
        };
        for (String[] c : singles) {
            Credentials a = new Credentials(c[1], c[2]);
            lines.add(String.join("\t",
                    c[0],
                    "single",
                    field(c[1]),
                    field(c[2]),
                    "-",
                    "-",
                    field(a.getMaskedPassword()),
                    flag(a.isEmpty()),
                    Integer.toString(a.hashCode()),
                    "-",
                    "-",
                    "-",
                    field(a.toString())));
        }

        String[][] pairs = {
            {"same_login_diff_password", "user", "one", "user", "two"},
            {"same_login_same_password", "user", "one", "user", "one"},
            {"diff_login", "user", "one", "other", "one"},
            {"both_empty", "", "", "", ""},
            {"empty_vs_password", "", "", "", "secret"},
        };
        for (String[] c : pairs) {
            Credentials a = new Credentials(c[1], c[2]);
            Credentials b = new Credentials(c[3], c[4]);
            lines.add(String.join("\t",
                    c[0],
                    "pair",
                    field(c[1]),
                    field(c[2]),
                    field(c[3]),
                    field(c[4]),
                    field(a.getMaskedPassword()),
                    flag(a.isEmpty()),
                    Integer.toString(a.hashCode()),
                    flag(a.equals(b)),
                    flag(a.equals(b, true)),
                    flag(a.hashCode() == b.hashCode()),
                    field(a.toString())));
        }
        writeLines(out, lines);
    }

    private static void writeAuthExceptionFixture(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: AuthException URL and message");
        lines.add(sourceHeader("AuthException"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id location message url message_out (null -> -, empty -> <empty>)");
        lines.add(String.join("\t", "case_id", "location", "message", "url", "message_out"));
        Object[][] cases = {
            {"no_message", "http://host/dir", null},
            {"empty_message", "http://host/dir", ""},
            {"bad_credentials", "ftp://host/dir", "bad credentials"},
            {"padded", "https://host/a?x=1", "  padded  "},
            {"with_credentials", "http://u:p@host/dir", "denied"},
        };
        for (Object[] c : cases) {
            FileURL url = FileURL.getFileURL((String) c[1]);
            String message = (String) c[2];
            AuthException exception = message == null
                    ? new AuthException(url)
                    : new AuthException(url, message);
            lines.add(String.join("\t",
                    (String) c[0],
                    field((String) c[1]),
                    field(message),
                    field(exception.getURL().toString(false, false)),
                    field(exception.getMessage())));
        }
        writeLines(out, lines);
    }

    private static final class ProxyProbeFile extends DummyFile {
        private AbstractFile parentFile;

        ProxyProbeFile(String location) throws MalformedURLException {
            super(FileURL.getFileURL(location));
        }

        @Override
        public long getDate() {
            return 1700000000123L;
        }

        @Override
        public long getSize() {
            return 4321;
        }

        @Override
        public boolean isDirectory() {
            return false;
        }

        @Override
        public boolean isArchive() {
            return true;
        }

        @Override
        public boolean isSymlink() {
            return true;
        }

        @Override
        public boolean isSystem() {
            return true;
        }

        @Override
        public boolean isHidden() {
            return true;
        }

        @Override
        public boolean canRead() {
            return false;
        }

        @Override
        public boolean exists() {
            return true;
        }

        @Override
        public boolean isRoot() {
            return false;
        }

        @Override
        public String getOwner() {
            return "owner-name";
        }

        @Override
        public boolean canGetOwner() {
            return true;
        }

        @Override
        public String getGroup() {
            return "group-name";
        }

        @Override
        public boolean canGetGroup() {
            return true;
        }

        @Override
        public FilePermissions getPermissions() {
            return new SimpleFilePermissions(0750, 0770);
        }

        @Override
        public PermissionBits getChangeablePermissions() {
            return new SimpleFilePermissions(0700, 0700);
        }

        @Override
        public String getPermissionsString() {
            return "probe-perms";
        }

        @Override
        public String getCanonicalPath() {
            return "ftp://host/real/file.txt";
        }

        @Override
        public AbstractFile getParent() {
            return parentFile;
        }

        @Override
        public void setParent(AbstractFile parent) {
            parentFile = parent;
        }

        @Override
        public AbstractFile getRoot() {
            return dummyFile("ftp://host/rootdir");
        }

        @Override
        public AbstractFile getVolume() {
            return dummyFile("ftp://host/volumedir");
        }

        @Override
        public InputStream getInputStream() {
            return new ByteArrayInputStream(new byte[]{1, 2, 3});
        }

        @Override
        public long getFreeSpace() {
            return 123456L;
        }

        @Override
        public long getTotalSpace() {
            return 654321L;
        }
    }

    private static String supportedOperations(AbstractFile file) {
        List<String> names = new ArrayList<>();
        for (FileOperation operation : FileOperation.values()) {
            if (file.isFileOperationSupported(operation)) {
                names.add(operation.name());
            }
        }
        return names.isEmpty() ? "-" : String.join(",", names);
    }

    private static String urlOf(AbstractFile file) {
        return file == null ? null : file.getAbsolutePath();
    }

    private static void writeProxyRow(List<String> lines, String caseId, AbstractFile proxy,
            AbstractFile probe, AbstractFile expectedAncestor, AbstractFile expectedTop) throws Exception {
        FilePermissions permissions = proxy.getPermissions();
        lines.add(String.join("\t",
                caseId,
                field(proxy.getURL().toString(false, false)),
                field(proxy.getName()),
                field(proxy.getExtension()),
                field(proxy.getBaseName()),
                field(proxy.getAbsolutePath()),
                field(proxy.getCanonicalPath()),
                field(proxy.getSeparator()),
                flag(proxy.isHidden()),
                flag(proxy.canRead()),
                flag(proxy.isRoot()),
                flag(proxy.isBrowsable()),
                Long.toString(proxy.getDate()),
                Long.toString(proxy.getSize()),
                field(urlOf(proxy.getParent())),
                flag(proxy.exists()),
                field(proxy.getOwner()),
                flag(proxy.canGetOwner()),
                field(proxy.getGroup()),
                flag(proxy.canGetGroup()),
                Integer.toString(permissions.getIntValue()),
                Integer.toString(permissions.getMask().getIntValue()),
                field(proxy.getPermissionsString()),
                Integer.toString(proxy.getChangeablePermissions().getIntValue()),
                flag(proxy.isDirectory()),
                flag(proxy.isArchive()),
                flag(proxy.isSymlink()),
                flag(proxy.isSystem()),
                Long.toString(proxy.getFreeSpace()),
                Long.toString(proxy.getTotalSpace()),
                field(urlOf(proxy.getRoot())),
                field(urlOf(proxy.getVolume())),
                field(supportedOperations(proxy)),
                field(proxy.toString()),
                flag(proxy.equals(probe)),
                flag(proxy.hashCode() == probe.hashCode()),
                flag(proxy.hasAncestor()),
                flag(proxy.getAncestor() == expectedAncestor),
                flag(proxy.getTopAncestor() == expectedTop),
                flag(proxy.hasAncestor(ProxyFile.class)),
                flag(proxy.hasAncestor(ProxyProbeFile.class)),
                flag(proxy.hasAncestor(CountingFile.class))));
    }

    private static void writeProxyFixture(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: ProxyFile delegates AbstractFile methods and ancestor queries");
        lines.add(sourceHeader("ProxyFile over ProxyProbeFile"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id url name extension base_name absolute_path canonical_path separator hidden "
                + "can_read is_root is_browsable date size parent_url exists owner can_get_owner group "
                + "can_get_group permissions_int permissions_mask permissions_string changeable_permissions "
                + "directory archive symlink system free_space total_space root_url volume_url supported_ops "
                + "to_string equals_probe hash_equal has_ancestor ancestor_is_proxied top_is_probe "
                + "ancestor_of_proxy ancestor_of_probe ancestor_of_string");
        lines.add(String.join("\t", "case_id", "url", "name", "extension", "base_name",
                "absolute_path", "canonical_path", "separator", "hidden", "can_read", "is_root",
                "is_browsable", "date", "size", "parent_url", "exists", "owner", "can_get_owner",
                "group", "can_get_group", "permissions_int", "permissions_mask", "permissions_string",
                "changeable_permissions", "directory", "archive", "symlink", "system", "free_space",
                "total_space", "root_url", "volume_url", "supported_ops", "to_string", "equals_probe",
                "hash_equal", "has_ancestor", "ancestor_is_proxied", "top_is_probe",
                "ancestor_of_proxy", "ancestor_of_probe", "ancestor_of_string"));

        AbstractFile probe = new ProxyProbeFile("ftp://host/dir/file.txt");
        AbstractFile direct = new ProxyFile(probe) {};
        writeProxyRow(lines, "direct", direct, probe, probe, probe);

        AbstractFile middle = new ProxyFile(probe) {};
        AbstractFile top = new ProxyFile(middle) {};
        writeProxyRow(lines, "chain", top, probe, middle, probe);
        writeLines(out, lines);
    }

    private static final class CountingFile extends DummyFile {
        private final java.util.TreeMap<String, Integer> calls = new java.util.TreeMap<>();
        private final boolean selfCanonical;
        private final AbstractFile parentFile = dummyFile("http://host/dir");
        private final AbstractFile rootFile = dummyFile("http://host/rootdir");
        private final AbstractFile volumeFile = dummyFile("http://host/volumedir");
        private final AbstractFile canonicalFile;
        private final AbstractFile[] childFiles = {
            dummyFile("http://host/dir/a.txt"),
            dummyFile("http://host/dir/b.txt"),
        };

        CountingFile() throws MalformedURLException {
            this(false);
        }

        CountingFile(boolean selfCanonical) throws MalformedURLException {
            super(FileURL.getFileURL("http://host/dir/counted.txt"));
            this.selfCanonical = selfCanonical;
            this.canonicalFile = selfCanonical ? this : dummyFile("http://host/real/counted.txt");
        }

        void hit(String name) {
            calls.merge(name, 1, Integer::sum);
        }

        int hits(String name) {
            return calls.getOrDefault(name, 0);
        }

        @Override
        public String getName() {
            hit("getName");
            return "counted.txt";
        }

        @Override
        public String getExtension() {
            hit("getExtension");
            return "txt";
        }

        @Override
        public String getAbsolutePath() {
            hit("getAbsolutePath");
            return "http://host/dir/counted.txt";
        }

        @Override
        public String getCanonicalPath() {
            hit("getCanonicalPath");
            return "http://host/real/counted.txt";
        }

        @Override
        public long getSize() {
            hit("getSize");
            return 42;
        }

        @Override
        public long getDate() {
            hit("getDate");
            return 1700000000123L;
        }

        @Override
        public boolean isSymlink() {
            hit("isSymlink");
            return false;
        }

        @Override
        public boolean isDirectory() {
            hit("isDirectory");
            return true;
        }

        @Override
        public boolean isArchive() {
            hit("isArchive");
            return false;
        }

        @Override
        public boolean isHidden() {
            hit("isHidden");
            return true;
        }

        @Override
        public long getFreeSpace() {
            hit("getFreeSpace");
            return 1000;
        }

        @Override
        public long getTotalSpace() {
            hit("getTotalSpace");
            return 2000;
        }

        @Override
        public boolean exists() {
            hit("exists");
            return true;
        }

        @Override
        public FilePermissions getPermissions() {
            hit("getPermissions");
            return new SimpleFilePermissions(0750, 0770);
        }

        @Override
        public PermissionBits getChangeablePermissions() {
            hit("getChangeablePermissions");
            return new SimpleFilePermissions(0700, 0700);
        }

        @Override
        public String getPermissionsString() {
            hit("getPermissionsString");
            return "cached-perms";
        }

        @Override
        public String getOwner() {
            hit("getOwner");
            return "owner-name";
        }

        @Override
        public String getGroup() {
            hit("getGroup");
            return "group-name";
        }

        @Override
        public boolean isRoot() {
            hit("isRoot");
            return false;
        }

        @Override
        public AbstractFile getParent() {
            hit("getParent");
            return parentFile;
        }

        @Override
        public AbstractFile getRoot() {
            hit("getRoot");
            return rootFile;
        }

        @Override
        public AbstractFile getVolume() {
            hit("getVolume");
            return volumeFile;
        }

        @Override
        public AbstractFile getCanonicalFile() {
            hit("getCanonicalFile");
            return canonicalFile;
        }

        @Override
        public AbstractFile[] ls() {
            hit("ls");
            return childFiles.clone();
        }
    }

    private static final String[] CACHED_METHODS = {
        "getSize", "getDate", "isSymlink", "isDirectory", "isArchive", "isHidden", "getName",
        "getExtension", "getAbsolutePath", "getCanonicalPath", "getFreeSpace", "getTotalSpace",
        "exists", "getPermissions", "getPermissionsString", "getOwner", "getGroup", "isRoot",
        "getParent", "getRoot", "getCanonicalFile", "getVolume", "getBaseName",
        "getChangeablePermissions",
    };

    private static String cachedMethodValue(String method, CachedFile cached) throws Exception {
        switch (method) {
            case "getSize": return Long.toString(cached.getSize());
            case "getDate": return Long.toString(cached.getDate());
            case "isSymlink": return flag(cached.isSymlink());
            case "isDirectory": return flag(cached.isDirectory());
            case "isArchive": return flag(cached.isArchive());
            case "isHidden": return flag(cached.isHidden());
            case "getName": return cached.getName();
            case "getExtension": return cached.getExtension();
            case "getAbsolutePath": return cached.getAbsolutePath();
            case "getCanonicalPath": return cached.getCanonicalPath();
            case "getFreeSpace": return Long.toString(cached.getFreeSpace());
            case "getTotalSpace": return Long.toString(cached.getTotalSpace());
            case "exists": return flag(cached.exists());
            case "getPermissions": {
                FilePermissions p = cached.getPermissions();
                return p.getIntValue() + "/" + p.getMask().getIntValue();
            }
            case "getPermissionsString": return cached.getPermissionsString();
            case "getOwner": return cached.getOwner();
            case "getGroup": return cached.getGroup();
            case "isRoot": return flag(cached.isRoot());
            case "getParent": return urlOf(cached.getParent());
            case "getRoot": return urlOf(cached.getRoot());
            case "getCanonicalFile": return urlOf(cached.getCanonicalFile());
            case "getVolume": return urlOf(cached.getVolume());
            case "getBaseName": return cached.getBaseName();
            case "getChangeablePermissions":
                return Integer.toString(cached.getChangeablePermissions().getIntValue());
            default: throw new IllegalStateException("unknown cached method: " + method);
        }
    }

    private static String cachedCounterKey(String method) {
        return "getBaseName".equals(method) ? "getName" : method;
    }

    private static void writeCachedFixtures(Path out, Path recursionOut) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: CachedFile lazy caching (underlying call counts and values)");
        lines.add(sourceHeader("CachedFile over a counting DummyFile"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id method value calls_first calls_second");
        lines.add(String.join("\t", "case_id", "method", "value", "calls_first", "calls_second"));
        for (String method : CACHED_METHODS) {
            CountingFile file = new CountingFile();
            CachedFile cached = new CachedFile(file, false);
            String counterKey = cachedCounterKey(method);
            String firstValue = cachedMethodValue(method, cached);
            int firstCalls = file.hits(counterKey);
            String secondValue = cachedMethodValue(method, cached);
            int secondCalls = file.hits(counterKey);
            if (!firstValue.equals(secondValue)) {
                throw new IllegalStateException("cached value changed for " + method);
            }
            lines.add(String.join("\t",
                    "cached",
                    method,
                    field(firstValue),
                    Integer.toString(firstCalls),
                    Integer.toString(secondCalls)));
        }
        writeLines(out, lines);

        List<String> recursionLines = new ArrayList<>();
        recursionLines.add("# fixture: CachedFile recursive wrapping of ls/parent/root/canonical file");
        recursionLines.add(sourceHeader("CachedFile(..., recursiveInstances)"));
        recursionLines.add("# regenerated_by: scripts/gen-fixtures.sh");
        recursionLines.add("# columns: scenario method value is_cached calls_first calls_second");
        recursionLines.add(String.join("\t", "scenario", "method", "value", "is_cached",
                "calls_first", "calls_second"));
        String[] recursionMethods = {"getParent", "getRoot", "getCanonicalFile", "ls"};
        for (String scenario : new String[]{"recursive", "non_recursive"}) {
            boolean recursive = "recursive".equals(scenario);
            for (String method : recursionMethods) {
                CountingFile file = new CountingFile();
                CachedFile cached = new CachedFile(file, recursive);
                String value;
                boolean isCached;
                int firstCalls;
                int secondCalls;
                switch (method) {
                    case "getParent": {
                        AbstractFile parent = cached.getParent();
                        firstCalls = file.hits("getParent");
                        value = urlOf(parent);
                        isCached = parent instanceof CachedFile;
                        AbstractFile another = cached.getParent();
                        secondCalls = file.hits("getParent");
                        if (!urlOf(another).equals(value)) {
                            throw new IllegalStateException("parent changed");
                        }
                        break;
                    }
                    case "getRoot": {
                        AbstractFile root = cached.getRoot();
                        firstCalls = file.hits("getRoot");
                        value = urlOf(root);
                        isCached = root instanceof CachedFile;
                        cached.getRoot();
                        secondCalls = file.hits("getRoot");
                        break;
                    }
                    case "getCanonicalFile": {
                        AbstractFile canonical = cached.getCanonicalFile();
                        firstCalls = file.hits("getCanonicalFile");
                        value = urlOf(canonical);
                        isCached = canonical instanceof CachedFile;
                        cached.getCanonicalFile();
                        secondCalls = file.hits("getCanonicalFile");
                        break;
                    }
                    case "ls": {
                        AbstractFile[] children = cached.ls();
                        firstCalls = file.hits("ls");
                        List<String> names = new ArrayList<>();
                        boolean allCached = true;
                        for (AbstractFile child : children) {
                            names.add(child.getName());
                            allCached &= child instanceof CachedFile;
                        }
                        value = String.join(",", names);
                        isCached = allCached;
                        cached.ls();
                        secondCalls = file.hits("ls");
                        break;
                    }
                    default:
                        throw new IllegalStateException(method);
                }
                recursionLines.add(String.join("\t",
                        scenario,
                        method,
                        field(value),
                        flag(isCached),
                        Integer.toString(firstCalls),
                        Integer.toString(secondCalls)));
            }
        }
        writeLines(recursionOut, recursionLines);
    }

    private static final class FactoryProbeFile extends DummyFile {
        private AbstractFile parent;

        FactoryProbeFile(FileURL url) {
            super(url);
        }

        @Override
        public AbstractFile getParent() {
            return parent;
        }

        @Override
        public void setParent(AbstractFile parent) {
            this.parent = parent;
        }
    }

    private static final class FixtureProvider implements ProtocolProvider {
        int calls;
        final String failure;

        FixtureProvider() {
            this(null);
        }

        FixtureProvider(String failure) {
            this.failure = failure;
        }

        @Override
        public AbstractFile getFile(FileURL url, Map<String, Object> instantiationParams) throws IOException {
            if (failure != null) {
                throw new IOException(failure);
            }
            calls++;
            return new FactoryProbeFile(url);
        }
    }

    private static void appendFactoryRow(List<String> lines, String caseId, String key, String value) {
        lines.add(String.join("\t", caseId, key, field(value)));
    }

    private static void writeFactoryOutcome(List<String> lines, String caseId, AbstractFile file,
            String error, int providerDelta, int authDelta, Boolean parentMatches) {
        String login = null;
        String password = null;
        String property = null;
        String fileUrl = null;
        if (error != null) {
            appendFactoryRow(lines, caseId, "status", "err");
            appendFactoryRow(lines, caseId, "error", error);
        } else {
            appendFactoryRow(lines, caseId, "status", "ok");
            appendFactoryRow(lines, caseId, "error", null);
            FileURL url = file.getURL();
            login = url.getLogin();
            password = url.getPassword();
            property = url.getProperty("authprop");
            fileUrl = url.toString(false, false);
        }
        appendFactoryRow(lines, caseId, "login", login);
        appendFactoryRow(lines, caseId, "password", password);
        appendFactoryRow(lines, caseId, "property", property);
        appendFactoryRow(lines, caseId, "file_url", fileUrl);
        appendFactoryRow(lines, caseId, "provider_calls", Integer.toString(providerDelta));
        appendFactoryRow(lines, caseId, "auth_calls", Integer.toString(authDelta));
        appendFactoryRow(lines, caseId, "parent_matches",
                parentMatches == null ? null : flag(parentMatches));
    }

    private static void writeFileFactoryFixture(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: FileFactory protocol registry, authentication and file resolution");
        lines.add(sourceHeader("FileFactory, ProtocolProvider, Authenticator"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id key value (null -> -, empty -> <empty>)");
        lines.add(String.join("\t", "case_id", "key", "value"));

        final String reg = "protocol_registration";
        appendFactoryRow(lines, reg, "before_registered", flag(FileFactory.isRegisteredProtocol("Fixture")));
        FixtureProvider first = new FixtureProvider();
        FixtureProvider second = new FixtureProvider();
        appendFactoryRow(lines, reg, "old_is_null", flag(FileFactory.registerProtocol("FiXtUrE", first) == null));
        appendFactoryRow(lines, reg, "registered_lower", flag(FileFactory.isRegisteredProtocol("fixture")));
        appendFactoryRow(lines, reg, "registered_upper", flag(FileFactory.isRegisteredProtocol("FIXTURE")));
        appendFactoryRow(lines, reg, "provider_is_first", flag(FileFactory.getProtocolProvider("FIXTURE") == first));
        appendFactoryRow(lines, reg, "in_protocols", flag(hasProtocol("fixture")));
        appendFactoryRow(lines, reg, "replace_returns_first",
                flag(FileFactory.registerProtocol("fixture", second) == first));
        appendFactoryRow(lines, reg, "provider_is_second", flag(FileFactory.getProtocolProvider("fixture") == second));
        appendFactoryRow(lines, reg, "unregister_returns_second",
                flag(FileFactory.unregisterProtocol("fIxTuRe") == second));
        appendFactoryRow(lines, reg, "after_unregister", flag(FileFactory.isRegisteredProtocol("fixture")));
        appendFactoryRow(lines, reg, "in_protocols_after", flag(hasProtocol("fixture")));
        appendFactoryRow(lines, reg, "unregister_missing_is_null",
                flag(FileFactory.unregisterProtocol("fixture") == null));

        final int[] authCalls = {0};
        Authenticator authenticator = url -> {
            authCalls[0]++;
            url.setCredentials(new Credentials("saved-user", "saved-pass"));
            url.setProperty("authprop", "yes");
        };
        FileFactory.setDefaultAuthenticator(authenticator);

        FixtureProvider ftp = new FixtureProvider();
        FixtureProvider http = new FixtureProvider();
        FixtureProvider nfs = new FixtureProvider();
        FileFactory.registerProtocol("ftp", ftp);
        FileFactory.registerProtocol("http", http);
        FileFactory.registerProtocol("nfs", nfs);

        {
            String caseId = "auth_required_no_credentials";
            FileURL url = FileURL.getFileURL("ftp://host/s1/path");
            int p = ftp.calls;
            int a = authCalls[0];
            AbstractFile file = FileFactory.getFile(url, true);
            writeFactoryOutcome(lines, caseId, file, null, ftp.calls - p, authCalls[0] - a, null);
        }
        {
            String caseId = "auth_optional_no_credentials";
            FileURL url = FileURL.getFileURL("http://host/s2/path");
            int p = http.calls;
            int a = authCalls[0];
            AbstractFile file = FileFactory.getFile(url, true);
            writeFactoryOutcome(lines, caseId, file, null, http.calls - p, authCalls[0] - a, null);
        }
        {
            String caseId = "no_auth_scheme";
            FileURL url = FileURL.getFileURL("nfs://host/s3/path");
            int p = nfs.calls;
            int a = authCalls[0];
            AbstractFile file = FileFactory.getFile(url, true);
            writeFactoryOutcome(lines, caseId, file, null, nfs.calls - p, authCalls[0] - a, null);
        }
        {
            String caseId = "existing_credentials";
            FileURL url = FileURL.getFileURL("ftp://given:pw@host/s4/path");
            int p = ftp.calls;
            int a = authCalls[0];
            AbstractFile file = FileFactory.getFile(url, true);
            writeFactoryOutcome(lines, caseId, file, null, ftp.calls - p, authCalls[0] - a, null);
        }
        {
            String caseId = "explicit_null_authenticator";
            FileURL url = FileURL.getFileURL("ftp://host/s5/path");
            int p = ftp.calls;
            int a = authCalls[0];
            AbstractFile file = FileFactory.getFile(url, null, null, Collections.<String, Object>emptyMap());
            writeFactoryOutcome(lines, caseId, file, null, ftp.calls - p, authCalls[0] - a, null);
        }
        {
            String caseId = "default_authenticator_null";
            FileFactory.setDefaultAuthenticator(null);
            FileURL url = FileURL.getFileURL("ftp://host/s6/path");
            int p = ftp.calls;
            int a = authCalls[0];
            AbstractFile file = FileFactory.getFile(url, true);
            FileFactory.setDefaultAuthenticator(authenticator);
            writeFactoryOutcome(lines, caseId, file, null, ftp.calls - p, authCalls[0] - a, null);
        }
        {
            String caseId = "parent";
            FileURL url = FileURL.getFileURL("ftp://host/s7/path");
            AbstractFile parent = dummyFile("ftp://host/parentdir");
            int p = ftp.calls;
            int a = authCalls[0];
            AbstractFile file = FileFactory.getFile(url, parent);
            writeFactoryOutcome(lines, caseId, file, null, ftp.calls - p, authCalls[0] - a,
                    file.getParent() == parent);
        }
        {
            String caseId = "local_file_skips_auth";
            FileURL.registerHandler("file", new DefaultSchemeHandler(
                    new DefaultSchemeParser(new DefaultPathCanonizer("/", null), false),
                    -1, "/", AuthenticationType.AUTHENTICATION_REQUIRED, null));
            FixtureProvider local = new FixtureProvider();
            FileFactory.registerProtocol("file", local);
            FileURL url = FileURL.getFileURL("file:///tmp/factory-local");
            int p = local.calls;
            int a = authCalls[0];
            AbstractFile file = FileFactory.getFile(url, true);
            writeFactoryOutcome(lines, caseId, file, null, local.calls - p, authCalls[0] - a, null);
        }
        {
            String caseId = "unknown_protocol";
            FileURL url = FileURL.getFileURL("nosuch://host/s8/path");
            int a = authCalls[0];
            String error = null;
            AbstractFile file = null;
            try {
                file = FileFactory.getFile(url, true);
            } catch (IOException e) {
                error = e.getMessage();
            }
            writeFactoryOutcome(lines, caseId, file, error, 0, authCalls[0] - a, null);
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

    // ------------------------------------------------------- archive core

    private static final class ProbeArchiver extends Archiver {
        ProbeArchiver() {
            super(new ByteArrayOutputStream());
        }

        @Override
        public OutputStream createEntry(String entryPath, AbstractFile file) {
            return null;
        }

        @Override
        public void close() {}

        String normalize(String entryPath, boolean isDirectory) {
            return normalizePath(entryPath, isDirectory);
        }
    }

    private static void generateArchive(Path dir) throws Exception {
        writeArchiveFormats(dir.resolve("formats.tsv"));
        writeArchiveNormalize(dir.resolve("normalize.tsv"));
        writeArchiveEntries(dir.resolve("entries.tsv"));
        writeArchiveTree(dir);
        writeArchiveProviders(dir.resolve("providers.tsv"));
        writeSingleEntryNames(dir.resolve("single_names.tsv"));
        writeZipNames(dir.resolve("zip_names.tsv"), dir.resolve("zip-cases"));
        writeIsoFixtures(dir);
        writeArFixtures(dir);
        writeCpioFixtures(dir);
        writeRpmFixtures(dir);
        writeLstFixtures(dir);
        writeSevenZipFixtures(dir);
        writeRarFixtures(dir);
    }

    private static void writeArchiveProviders(Path out) throws Exception {
        ArchiveFormatProvider[] providers = {
            new ZipFormatProvider(),
            new TarFormatProvider(),
            new GzipFormatProvider(),
            new Bzip2FormatProvider(),
            new XzFormatProvider(),
            new IsoFormatProvider(),
            new ArFormatProvider(),
            new CpioFormatProvider(),
            new RpmFormatProvider(),
            new LstFormatProvider(),
            new SevenZipFormatProvider(),
            new RarFormatProvider(),
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: ArchiveFormatProvider extensions (Java providers)");
        lines.add(sourceHeader("Zip/Tar/Gzip/Bzip2/Xz/Iso/Ar/Cpio/Rpm/Lst/SevenZip/Rar FormatProvider.getExtensions"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: provider format_name extensions");
        lines.add(String.join("\t", "provider", "format_name", "extensions"));
        String[] names = {"zip", "tar", "gzip", "bzip2", "xz", "iso", "ar", "cpio", "rpm", "lst", "sevenzip", "rar"};
        for (int i = 0; i < providers.length; i++) {
            lines.add(String.join("\t",
                    providers[i].getClass().getSimpleName(),
                    names[i],
                    String.join(",", providers[i].getExtensions())));
        }
        writeLines(out, lines);
    }

    private static void writeSingleEntryNames(Path out) throws Exception {
        Path temp = Files.createTempDirectory("mc-fixtures-single-");
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: single-entry compressed archive entry names (Gzip/Bzip2/Xz ArchiveFile)");
        lines.add(sourceHeader("GzipArchiveFile/Bzip2ArchiveFile/XzArchiveFile.getEntryIterator"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id format filename entry_path entry_name entry_size entry_dir entry_date");
        lines.add(String.join("\t",
                "case_id", "format", "filename", "entry_path", "entry_name",
                "entry_size", "entry_dir", "entry_date"));
        String[][] cases = {
            {"gzip_txt", "gzip", "foo.txt.gz"},
            {"gzip_tgz", "gzip", "foo.tgz"},
            {"gzip_targz", "gzip", "foo.tar.gz"},
            {"gzip_upper", "gzip", "Archive.TGZ"},
            {"bzip2_bz2", "bzip2", "foo.tar.bz2"},
            {"bzip2_tbz2", "bzip2", "foo.tbz2"},
            {"xz_xz", "xz", "foo.tar.xz"},
            {"xz_txz", "xz", "foo.txz"},
        };
        try {
            for (String[] row : cases) {
                Path file = temp.resolve(row[2]);
                Files.write(file, new byte[]{'x'});
                Files.setLastModifiedTime(file, FileTime.fromMillis(1700000000000L));
                AbstractArchiveFile archive = switch (row[1]) {
                    case "gzip" -> new GzipArchiveFile(FileFactory.getFile(file.toString()));
                    case "bzip2" -> new Bzip2ArchiveFile(FileFactory.getFile(file.toString()));
                    default -> new XzArchiveFile(FileFactory.getFile(file.toString()));
                };
                ArchiveEntryIterator iterator = archive.getEntryIterator();
                ArchiveEntry entry = iterator.nextEntry();
                iterator.close();
                lines.add(String.join("\t",
                        row[0], row[1], row[2],
                        escapeField(entry.getPath()), escapeField(entry.getName()),
                        Long.toString(entry.getSize()), flag(entry.isDirectory()),
                        Long.toString(entry.getDate())));
            }
        } finally {
            deleteRecursively(temp);
        }
        writeLines(out, lines);
    }

    private static byte[] rawZip(byte[] name, int flags, byte[] content, byte[] extra,
                                 int versionMadeBy, int externalAttrs) throws Exception {
        // Детерминированный STORED zip: дата 1980-01-01 (0x0021), время 0.
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        CRC32 crc = new CRC32();
        crc.update(content);
        int extraLen = extra == null ? 0 : extra.length;
        writeLe(out, 0x04034b50L, 4);
        writeLe(out, 20, 2);
        writeLe(out, flags, 2);
        writeLe(out, 0, 2);
        writeLe(out, 0, 2);
        writeLe(out, 0x0021, 2);
        writeLe(out, crc.getValue(), 4);
        writeLe(out, content.length, 4);
        writeLe(out, content.length, 4);
        writeLe(out, name.length, 2);
        writeLe(out, extraLen, 2);
        out.write(name);
        if (extra != null) out.write(extra);
        out.write(content);
        int cdOffset = out.size();
        writeLe(out, 0x02014b50L, 4);
        writeLe(out, versionMadeBy, 2);
        writeLe(out, 20, 2);
        writeLe(out, flags, 2);
        writeLe(out, 0, 2);
        writeLe(out, 0, 2);
        writeLe(out, 0x0021, 2);
        writeLe(out, crc.getValue(), 4);
        writeLe(out, content.length, 4);
        writeLe(out, content.length, 4);
        writeLe(out, name.length, 2);
        writeLe(out, extraLen, 2);
        writeLe(out, 0, 2);
        writeLe(out, 0, 2);
        writeLe(out, 0, 2);
        writeLe(out, externalAttrs, 4);
        writeLe(out, 0, 4);
        out.write(name);
        if (extra != null) out.write(extra);
        int cdSize = out.size() - cdOffset;
        writeLe(out, 0x06054b50L, 4);
        writeLe(out, 0, 2);
        writeLe(out, 0, 2);
        writeLe(out, 1, 2);
        writeLe(out, 1, 2);
        writeLe(out, cdSize, 4);
        writeLe(out, cdOffset, 4);
        writeLe(out, 0, 2);
        return out.toByteArray();
    }

    private static void writeLe(ByteArrayOutputStream out, long value, int count) {
        for (int i = 0; i < count; i++) {
            out.write((int) ((value >> (8 * i)) & 0xFF));
        }
    }

    private static byte[] unicodePathExtra(byte[] rawName, String unicode) throws Exception {
        byte[] encoded = unicode.getBytes(StandardCharsets.UTF_8);
        ByteArrayOutputStream data = new ByteArrayOutputStream();
        data.write(1);
        CRC32 crc = new CRC32();
        crc.update(rawName);
        writeLe(data, crc.getValue(), 4);
        data.write(encoded);
        byte[] body = data.toByteArray();
        ByteArrayOutputStream extra = new ByteArrayOutputStream();
        writeLe(extra, 0x7075, 2);
        writeLe(extra, body.length, 2);
        extra.write(body);
        return extra.toByteArray();
    }

    private static void writeZipNames(Path out, Path casesDir) throws Exception {
        Files.createDirectories(casesDir);
        record ZipCase(String id, byte[] rawName, int flags, byte[] extra,
                       int versionMadeBy, int externalAttrs, byte[] content) {}
        byte[] asciiOld = "oldname.txt".getBytes(StandardCharsets.US_ASCII);
        byte[] bomName = archiveJoinBytes(new byte[]{(byte) 0xEF, (byte) 0xBB, (byte) 0xBF},
                "bom.txt".getBytes(StandardCharsets.UTF_8));
        ZipCase[] cases = {
            new ZipCase("utf8_flag", "папка/файл.txt".getBytes(StandardCharsets.UTF_8),
                    0x800, null, 0x0331, 0, "x".getBytes(StandardCharsets.UTF_8)),
            new ZipCase("utf8_no_flag", "папка/файл.txt".getBytes(StandardCharsets.UTF_8),
                    0, null, 0x0014, 0, "x".getBytes(StandardCharsets.UTF_8)),
            new ZipCase("cp437", new byte[]{'c', 'a', 'f', (byte) 0x82, '.', 't', 'x', 't'},
                    0, null, 0x0014, 0, "x".getBytes(StandardCharsets.UTF_8)),
            new ZipCase("cp866", "папка/файл.txt".getBytes("IBM866"),
                    0, null, 0x0014, 0, "x".getBytes(StandardCharsets.UTF_8)),
            new ZipCase("unicode_extra", asciiOld, 0, unicodePathExtra(asciiOld, "новое.txt"),
                    0x0014, 0, "x".getBytes(StandardCharsets.UTF_8)),
            new ZipCase("utf8_bom", bomName, 0, null, 0x0014, 0,
                    "x".getBytes(StandardCharsets.UTF_8)),
            new ZipCase("utf8_bom_flag", bomName, 0x800, null, 0x0331, 0,
                    "x".getBytes(StandardCharsets.UTF_8)),
            new ZipCase("invalid_utf8_flag",
                    new byte[]{'b', 'a', 'd', (byte) 0xFF, '.', 't', 'x', 't'},
                    0x800, null, 0x0331, 0, "x".getBytes(StandardCharsets.UTF_8)),
            new ZipCase("unix_mode_file", "f".getBytes(StandardCharsets.US_ASCII),
                    0, null, 0x0331, 0x8180 << 16, "x".getBytes(StandardCharsets.UTF_8)),
            new ZipCase("fat_high_mode", "g".getBytes(StandardCharsets.US_ASCII),
                    0, null, 0x0014, 0x8180 << 16, "x".getBytes(StandardCharsets.UTF_8)),
            new ZipCase("unix_mode_zero", "z".getBytes(StandardCharsets.US_ASCII),
                    0, null, 0x0331, 0, "".getBytes(StandardCharsets.UTF_8)),
            new ZipCase("symlink", "link".getBytes(StandardCharsets.UTF_8),
                    0, null, 0x0331, 0xA1FF << 16, "target.txt".getBytes(StandardCharsets.UTF_8)),
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: zip entry names/encodings and Unix attributes read by original ZipArchiveFile");
        lines.add(sourceHeader("ZipArchiveFile + AbstractArchiveEntryFile.getInputStream"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# input: archives/zip-cases/<case_id>.zip (deterministic STORED zip, 1980-01-01 UTC)");
        lines.add("# columns: case_id flags platform unix_mode java_path java_name java_perm_int java_perm_mask java_symlink java_link_target content_hex");
        lines.add(String.join("\t",
                "case_id", "flags", "platform", "unix_mode", "java_path", "java_name",
                "java_perm_int", "java_perm_mask", "java_symlink", "java_link_target",
                "content_hex"));
        for (ZipCase c : cases) {
            byte[] zip = rawZip(c.rawName, c.flags, c.content, c.extra, c.versionMadeBy, c.externalAttrs);
            Path file = casesDir.resolve(c.id + ".zip");
            Files.write(file, zip);
            ZipArchiveFile archive = new ZipArchiveFile(FileFactory.getFile(file.toString()));
            ArchiveEntryIterator iterator = archive.getEntryIterator();
            ArchiveEntry entry = iterator.nextEntry();
            iterator.close();
            byte[] readContent;
            try (InputStream in = archive.getEntryInputStream(entry, null)) {
                readContent = in.readAllBytes();
            }
            String linkTarget;
            if (entry.getLinkTarget() == null) {
                linkTarget = "-";
            } else if (entry.getLinkTarget().isEmpty()) {
                linkTarget = "<empty>";
            } else {
                linkTarget = escapeField(entry.getLinkTarget());
            }
            int platform = (c.versionMadeBy >> 8) & 0x0F;
            int unixMode = (c.externalAttrs >>> 16) & 0xFFFF;
            lines.add(String.join("\t",
                    c.id,
                    Integer.toString(c.flags),
                    Integer.toString(platform),
                    octal4(unixMode),
                    escapeField(entry.getPath()),
                    escapeField(entry.getName()),
                    octal4(entry.getPermissions().getIntValue()),
                    octal4(entry.getPermissions().getMask().getIntValue()),
                    flag(entry.isSymlink()),
                    linkTarget,
                    HexFormat.of().formatHex(readContent)));
        }
        writeLines(out, lines);
    }

    // -------------------------------------------------------------- iso

    private static final int ISO_LOGICAL_SECTOR = 2048;
    private static final int ISO_DATE_YEAR = 123; // 2023
    private static final int ISO_DATE_MONTH = 11;
    private static final int ISO_DATE_DAY = 14;
    private static final int ISO_DATE_HOUR = 22;
    private static final int ISO_DATE_MINUTE = 13;
    private static final int ISO_DATE_SECOND = 20;
    private static final int ISO_DATE_TZ = 8; // +2:00 в 15-минутных интервалах

    /** Узел дерева для сборки детерминированного ISO-образа. */
    private static final class IsoNode {
        final String isoName;
        final String jolietName;
        final byte[] content;
        final List<IsoNode> children = new ArrayList<>();
        int dirSector = -1;
        int dirSize = -1;
        int jolietSector = -1;
        int jolietSize = -1;
        int dataSector = -1;

        IsoNode(String isoName, String jolietName, byte[] content) {
            this.isoName = isoName;
            this.jolietName = jolietName == null ? isoName : jolietName;
            this.content = content;
        }

        boolean isDirectory() {
            return content == null;
        }
    }

    private static IsoNode isoDir(String isoName, String jolietName, IsoNode... children) {
        IsoNode node = new IsoNode(isoName, jolietName, null);
        node.children.addAll(Arrays.asList(children));
        return node;
    }

    private static IsoNode isoFile(String isoName, String jolietName, byte[] content) {
        return new IsoNode(isoName, jolietName, content);
    }

    private static byte[] isoPattern(int length) {
        byte[] data = new byte[length];
        for (int i = 0; i < length; i++) {
            data[i] = (byte) (i % 251);
        }
        return data;
    }

    private static void putLe16(byte[] buffer, int offset, int value) {
        buffer[offset] = (byte) (value & 0xFF);
        buffer[offset + 1] = (byte) ((value >>> 8) & 0xFF);
    }

    private static void putBe16(byte[] buffer, int offset, int value) {
        buffer[offset] = (byte) ((value >>> 8) & 0xFF);
        buffer[offset + 1] = (byte) (value & 0xFF);
    }

    private static void putLe32(byte[] buffer, int offset, int value) {
        for (int i = 0; i < 4; i++) {
            buffer[offset + i] = (byte) ((value >>> (8 * i)) & 0xFF);
        }
    }

    private static void putBe32(byte[] buffer, int offset, int value) {
        for (int i = 0; i < 4; i++) {
            buffer[offset + i] = (byte) ((value >>> (8 * (3 - i))) & 0xFF);
        }
    }

    private static void putBoth16(byte[] buffer, int offset, int value) {
        putLe16(buffer, offset, value);
        putBe16(buffer, offset + 2, value);
    }

    private static void putBoth32(byte[] buffer, int offset, int value) {
        putLe32(buffer, offset, value);
        putBe32(buffer, offset + 4, value);
    }

    private static byte[] isoRecord(byte[] name, int sector, int size, boolean directory) {
        int length = 33 + name.length + (name.length % 2 == 0 ? 1 : 0);
        byte[] record = new byte[length];
        record[0] = (byte) length;
        putBoth32(record, 2, sector);
        putBoth32(record, 10, size);
        record[18] = (byte) ISO_DATE_YEAR;
        record[19] = (byte) ISO_DATE_MONTH;
        record[20] = (byte) ISO_DATE_DAY;
        record[21] = (byte) ISO_DATE_HOUR;
        record[22] = (byte) ISO_DATE_MINUTE;
        record[23] = (byte) ISO_DATE_SECOND;
        record[24] = (byte) ISO_DATE_TZ;
        record[25] = (byte) (directory ? 0x02 : 0x00);
        putBoth16(record, 28, 1);
        record[32] = (byte) name.length;
        System.arraycopy(name, 0, record, 33, name.length);
        return record;
    }

    private static void appendIsoRecord(ByteArrayOutputStream out, byte[] record) {
        int offsetInSector = out.size() % ISO_LOGICAL_SECTOR;
        for (int i = offsetInSector; i < ISO_LOGICAL_SECTOR && i + record.length > ISO_LOGICAL_SECTOR; i++) {
            out.write(0);
        }
        out.writeBytes(record);
    }

    private static byte[] isoDirectoryData(
            IsoNode dir, int selfSector, int selfSize, int parentSector, int parentSize,
            boolean joliet) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        appendIsoRecord(out, isoRecord(new byte[]{0}, selfSector, selfSize, true));
        appendIsoRecord(out, isoRecord(new byte[]{1}, parentSector, parentSize, true));
        List<IsoNode> sorted = new ArrayList<>(dir.children);
        sorted.sort(Comparator.comparing(node -> joliet ? node.jolietName : node.isoName));
        for (IsoNode child : sorted) {
            String name = joliet ? child.jolietName : child.isoName;
            byte[] encoded = name.getBytes(joliet ? StandardCharsets.UTF_16BE : StandardCharsets.UTF_8);
            if (child.isDirectory()) {
                int sector = joliet ? child.jolietSector : child.dirSector;
                int size = joliet ? child.jolietSize : child.dirSize;
                appendIsoRecord(out, isoRecord(encoded, sector, size, true));
            } else {
                appendIsoRecord(out, isoRecord(encoded, child.dataSector, child.content.length, false));
            }
        }
        return out.toByteArray();
    }

    private static byte[] isoDescriptor(
            int type, String volumeId, int totalSectors, byte[] rootRecord, byte[] escape) {
        byte[] sector = new byte[ISO_LOGICAL_SECTOR];
        sector[0] = (byte) type;
        byte[] signature = "CD001".getBytes(StandardCharsets.US_ASCII);
        System.arraycopy(signature, 0, sector, 1, signature.length);
        sector[6] = 1;
        byte[] id = volumeId.getBytes(StandardCharsets.US_ASCII);
        System.arraycopy(id, 0, sector, 40, Math.min(id.length, 32));
        putBoth32(sector, 80, totalSectors);
        putBoth16(sector, 120, 1);
        putBoth16(sector, 124, 1);
        putBoth16(sector, 128, ISO_LOGICAL_SECTOR);
        if (escape != null) {
            System.arraycopy(escape, 0, sector, 88, escape.length);
        }
        if (rootRecord != null) {
            System.arraycopy(rootRecord, 0, sector, 156, rootRecord.length);
        }
        sector[881] = 1;
        return sector;
    }

    private static void collectIsoNodes(IsoNode node, List<IsoNode> dirs, List<IsoNode> files) {
        if (node.isDirectory()) {
            dirs.add(node);
            for (IsoNode child : node.children) {
                collectIsoNodes(child, dirs, files);
            }
        } else {
            files.add(node);
        }
    }

    private static int isoBlocks(int length) {
        return (length + ISO_LOGICAL_SECTOR - 1) / ISO_LOGICAL_SECTOR;
    }

    private static byte[] buildIsoImage(
            IsoNode root, int sectorSize, boolean joliet, byte[] escape, boolean svdAfterBoot) {
        List<IsoNode> dirs = new ArrayList<>();
        List<IsoNode> files = new ArrayList<>();
        collectIsoNodes(root, dirs, files);

        int next = 16;
        int pvdSector = next++;
        int bootSector = -1;
        int svdSector = -1;
        if (joliet) {
            if (svdAfterBoot) {
                bootSector = next++;
            }
            svdSector = next++;
        }
        int terminatorSector = next++;

        for (IsoNode dir : dirs) {
            dir.dirSize = isoDirectoryData(dir, 0, 0, 0, 0, false).length;
            dir.dirSector = next;
            next += isoBlocks(dir.dirSize);
        }
        if (joliet) {
            for (IsoNode dir : dirs) {
                dir.jolietSize = isoDirectoryData(dir, 0, 0, 0, 0, true).length;
                dir.jolietSector = next;
                next += isoBlocks(dir.jolietSize);
            }
        }
        for (IsoNode file : files) {
            file.dataSector = next;
            next += isoBlocks(file.content.length);
        }

        // Java-оригинал ищет Joliet SVD в секторах 17..32 и падает на EOF, поэтому
        // образ дополняется нулевыми секторами до 33.
        int totalSectors = Math.max(next, 33);
        while (true) {
            long bytes = (long) totalSectors * sectorSize;
            int detected = (bytes % 2352 == 0) ? 2352 : (bytes % 2336 == 0) ? 2336 : 2048;
            if (detected == sectorSize) {
                break;
            }
            totalSectors++;
        }

        int dataOffset = sectorSize == 2352 ? 24 : sectorSize == 2336 ? 8 : 0;
        byte[] image = new byte[totalSectors * sectorSize];

        byte[] pvdRoot = isoRecord(new byte[]{0}, root.dirSector, root.dirSize, true);
        byte[] pvd = isoDescriptor(1, "FIXTURES", totalSectors, pvdRoot, null);
        System.arraycopy(pvd, 0, image, pvdSector * sectorSize + dataOffset, ISO_LOGICAL_SECTOR);
        if (bootSector >= 0) {
            byte[] boot = isoDescriptor(0, "", totalSectors, null, null);
            System.arraycopy(boot, 0, image, bootSector * sectorSize + dataOffset, ISO_LOGICAL_SECTOR);
        }
        if (svdSector >= 0) {
            byte[] svdRoot = isoRecord(new byte[]{0}, root.jolietSector, root.jolietSize, true);
            byte[] svd = isoDescriptor(2, "FIXTURES", totalSectors, svdRoot, escape);
            System.arraycopy(svd, 0, image, svdSector * sectorSize + dataOffset, ISO_LOGICAL_SECTOR);
        }
        byte[] terminator = isoDescriptor(255, "", totalSectors, null, null);
        System.arraycopy(terminator, 0, image, terminatorSector * sectorSize + dataOffset, ISO_LOGICAL_SECTOR);

        for (IsoNode dir : dirs) {
            IsoNode parent = findIsoParent(root, dir);
            int parentSector = parent == null ? dir.dirSector : parent.dirSector;
            int parentSize = parent == null ? dir.dirSize : parent.dirSize;
            byte[] data = isoDirectoryData(dir, dir.dirSector, dir.dirSize, parentSector, parentSize, false);
            System.arraycopy(data, 0, image, dir.dirSector * sectorSize + dataOffset, data.length);
        }
        if (joliet) {
            for (IsoNode dir : dirs) {
                IsoNode parent = findIsoParent(root, dir);
                int parentSector = parent == null ? dir.jolietSector : parent.jolietSector;
                int parentSize = parent == null ? dir.jolietSize : parent.jolietSize;
                byte[] data = isoDirectoryData(dir, dir.jolietSector, dir.jolietSize, parentSector, parentSize, true);
                System.arraycopy(data, 0, image, dir.jolietSector * sectorSize + dataOffset, data.length);
            }
        }
        for (IsoNode file : files) {
            int offset = file.dataSector * sectorSize + dataOffset;
            System.arraycopy(file.content, 0, image, offset, file.content.length);
        }
        return image;
    }

    private static IsoNode findIsoParent(IsoNode root, IsoNode target) {
        for (IsoNode child : root.children) {
            if (child == target) {
                return root;
            }
            if (child.isDirectory()) {
                IsoNode found = findIsoParent(child, target);
                if (found != null) {
                    return found;
                }
            }
        }
        return null;
    }

    private static IsoNode isoPlainTree() {
        return isoDir("", "",
                isoDir("DOCS", null,
                        isoFile("README.TXT;1", null, "hello iso\n".getBytes(StandardCharsets.UTF_8)),
                        isoDir("SUB", null,
                                isoFile("NESTED.BIN;1", null, new byte[]{0, 1, 2, (byte) 0xff}))),
                isoFile("EMPTY.;1", null, new byte[0]),
                isoFile("DATA.BIN;1", null, isoPattern(3000)));
    }

    private static IsoNode isoJolietTree() {
        return isoDir("", "",
                isoDir("DOCS", "Документы",
                        isoFile("README.TXT;1", "файл.txt;1", "joliet тело\n".getBytes(StandardCharsets.UTF_8)),
                        isoFile("LONG.TXT;1", "a-long-file-name-for-joliet-level-two-check.txt;1",
                                "long\n".getBytes(StandardCharsets.UTF_8))),
                isoFile("PLAIN.TXT;1", "plain.txt;1", "ascii\n".getBytes(StandardCharsets.UTF_8)));
    }

    private static void writeIsoFixtures(Path dir) throws Exception {
        Path cases = dir.resolve("iso-cases");
        Files.createDirectories(cases);
        byte[] jolietEscape = new byte[]{0x25, 0x2F, 0x43};
        Files.write(cases.resolve("plain.iso"), buildIsoImage(isoPlainTree(), 2048, false, null, false));
        Files.write(cases.resolve("joliet.iso"), buildIsoImage(isoJolietTree(), 2048, true, jolietEscape, true));
        Files.write(cases.resolve("raw2352.iso"), buildIsoImage(isoPlainTree(), 2352, false, null, false));
        Files.write(cases.resolve("raw2336.iso"), buildIsoImage(isoPlainTree(), 2336, false, null, false));

        List<String> lines = new ArrayList<>();
        lines.add("# fixture: ISO9660/Joliet entries and contents read by original IsoArchiveFile");
        lines.add(sourceHeader("IsoArchiveFile/IsoParser.parse_dir + IsoEntryInputStream"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# input: archives/iso-cases/<case_id>.iso (deterministic images built from archives/spec)");
        lines.add("# columns: case_id path dir date_seconds size content_hex ('-' for directories)");
        lines.add(String.join("\t", "case_id", "path", "dir", "date_seconds", "size", "content_hex"));
        for (String caseId : new String[]{"plain", "joliet", "raw2352", "raw2336"}) {
            Path file = cases.resolve(caseId + ".iso");
            IsoArchiveFile archive = new IsoArchiveFile(FileFactory.getFile(file.toString()));
            ArchiveEntryIterator iterator = archive.getEntryIterator();
            ArchiveEntry entry;
            int count = 0;
            while ((entry = iterator.nextEntry()) != null) {
                String content = "-";
                if (!entry.isDirectory()) {
                    try (InputStream in = archive.getEntryInputStream(entry, iterator)) {
                        content = HexFormat.of().formatHex(in.readAllBytes());
                    }
                }
                lines.add(String.join("\t",
                        caseId,
                        escapeField(entry.getPath()),
                        flag(entry.isDirectory()),
                        Long.toString(entry.getDate() / 1000),
                        Long.toString(entry.getSize()),
                        content));
                count++;
            }
            iterator.close();
            if (count == 0) {
                throw new IllegalStateException("iso fixture " + caseId + ": no entries parsed");
            }
        }
        writeLines(dir.resolve("iso_entries.tsv"), lines);
    }

    // ------------------------------------------------------- ar/cpio/rpm/lst

    private static byte[] arHeader(String nameField, long date, long size) {
        byte[] header = new byte[60];
        Arrays.fill(header, (byte) ' ');
        String text = String.format(
                Locale.ROOT, "%-16s%-12d%-6d%-6d%-8o%-10d",
                nameField, date, 0L, 0L, 0100644, size);
        byte[] textBytes = text.getBytes(StandardCharsets.US_ASCII);
        System.arraycopy(textBytes, 0, header, 0, Math.min(textBytes.length, 58));
        header[58] = '`';
        header[59] = '\n';
        return header;
    }

    private static void writeArMember(
            ByteArrayOutputStream out, String nameField, long date, byte[] data) throws Exception {
        out.writeBytes(arHeader(nameField, date, data.length));
        out.writeBytes(data);
        if ((data.length & 1) != 0) {
            out.write(0);
        }
    }

    private static void writeArExtendedMember(
            ByteArrayOutputStream out, String nameField, long date,
            byte[] extendedName, byte[] data) throws Exception {
        long rawSize = extendedName.length + data.length;
        out.writeBytes(arHeader(nameField, date, rawSize));
        out.writeBytes(extendedName);
        out.writeBytes(data);
        if ((rawSize & 1) != 0) {
            out.write(0);
        }
    }

    private static byte[] buildPlainAr() throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.writeBytes("!<arch>\n".getBytes(StandardCharsets.US_ASCII));
        writeArMember(out, "hello.txt", 1700000000L, "hello ar\n".getBytes(StandardCharsets.UTF_8));
        writeArMember(out, "nested.txt", 1700000001L, "nested\n".getBytes(StandardCharsets.UTF_8));
        writeArMember(out, "empty.txt", 1700000002L, new byte[0]);
        return out.toByteArray();
    }

    private static byte[] buildBsdAr() throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.writeBytes("!<arch>\n".getBytes(StandardCharsets.US_ASCII));
        byte[] name = "a-very-long-bsd-name.txt\0\0".getBytes(StandardCharsets.US_ASCII);
        if (name.length != 26) {
            throw new IllegalStateException("unexpected extended name length " + name.length);
        }
        writeArExtendedMember(
                out, "#1/26", 1700000010L, name, "bsd data\n".getBytes(StandardCharsets.UTF_8));
        writeArMember(out, "short.txt", 1700000011L, "short".getBytes(StandardCharsets.UTF_8));
        return out.toByteArray();
    }

    private static byte[] buildGnuAr() throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.writeBytes("!<arch>\n".getBytes(StandardCharsets.US_ASCII));
        writeArMember(out, "/", 1700000020L, new byte[]{0, 0, 0, 0});
        byte[] table = "very-long-gnu-name-one.txt/\nsecond-long-gnu-name/\n"
                .getBytes(StandardCharsets.US_ASCII);
        out.writeBytes(arHeader("//", 0L, table.length));
        out.writeBytes(table);
        if ((table.length & 1) != 0) {
            out.write(0);
        }
        writeArMember(out, "/0", 1700000021L, "one\n".getBytes(StandardCharsets.UTF_8));
        int secondOffset = "very-long-gnu-name-one.txt/\n".length();
        writeArMember(out, "/" + secondOffset, 1700000022L, "two\n".getBytes(StandardCharsets.UTF_8));
        writeArMember(out, "plain", 1700000023L, "plain".getBytes(StandardCharsets.UTF_8));
        return out.toByteArray();
    }

    private static int appendArchiveEntryRows(
            List<String> lines, String caseId, AbstractArchiveFile archive) throws Exception {
        ArchiveEntryIterator iterator = archive.getEntryIterator();
        ArchiveEntry entry;
        int count = 0;
        while ((entry = iterator.nextEntry()) != null) {
            String content = "-";
            if (!entry.isDirectory()) {
                try (InputStream in = archive.getEntryInputStream(entry, iterator)) {
                    content = HexFormat.of().formatHex(in.readAllBytes());
                }
            }
            lines.add(String.join("\t",
                    caseId,
                    escapeField(entry.getPath()),
                    flag(entry.isDirectory()),
                    Long.toString(entry.getDate()),
                    Long.toString(entry.getSize()),
                    content));
            count++;
        }
        iterator.close();
        if (count == 0) {
            throw new IllegalStateException("archive fixture " + caseId + ": no entries parsed");
        }
        return count;
    }

    private static List<String> archiveEntriesHeader(
            String fixture, String source, String input) {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: " + fixture);
        lines.add(sourceHeader(source));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# input: " + input);
        lines.add("# columns: case_id path dir date_ms size content_hex ('-' for directories)");
        lines.add(String.join("\t", "case_id", "path", "dir", "date_ms", "size", "content_hex"));
        return lines;
    }

    private static void writeArFixtures(Path dir) throws Exception {
        Path cases = dir.resolve("ar-cases");
        Files.createDirectories(cases);
        String[] names = {"plain", "bsd_names", "gnu_names"};
        byte[][] contents = {buildPlainAr(), buildBsdAr(), buildGnuAr()};
        List<String> lines = archiveEntriesHeader(
                "Unix ar entries read by original ArArchiveFile",
                "ArArchiveFile/ArArchiveEntryIterator",
                "archives/ar-cases/<case_id>.ar (deterministic archives built by Fixtures.java)");
        for (int i = 0; i < names.length; i++) {
            Path file = cases.resolve(names[i] + ".ar");
            Files.write(file, contents[i]);
            AbstractArchiveFile archive = new ArFormatProvider().getFile(FileFactory.getFile(file.toString()));
            appendArchiveEntryRows(lines, names[i], archive);
        }
        writeLines(dir.resolve("ar_entries.tsv"), lines);
    }

    private static byte[] cpioNewc(
            String name, byte[] data, int mode, long mtime, int ino) throws Exception {
        byte[] nameBytes = archiveJoinBytes(
                name.getBytes(StandardCharsets.UTF_8), new byte[]{0});
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        String header = String.format(
                Locale.ROOT,
                "070701%08x%08x%08x%08x%08x%08x%08x%08x%08x%08x%08x%08x%08x",
                ino, mode, 0, 0, 1, mtime, data.length, 0, 0, 0, 0, nameBytes.length, 0);
        if (header.length() != 110) {
            throw new IllegalStateException("bad cpio header length " + header.length());
        }
        out.writeBytes(header.getBytes(StandardCharsets.US_ASCII));
        out.writeBytes(nameBytes);
        while (out.size() % 4 != 0) {
            out.write(0);
        }
        out.writeBytes(data);
        while (out.size() % 4 != 0) {
            out.write(0);
        }
        return out.toByteArray();
    }

    private static byte[] buildCpioBasic() throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.writeBytes(cpioNewc(
                "./hello.txt", "hello cpio\n".getBytes(StandardCharsets.UTF_8),
                0100644, 1700000000L, 1));
        out.writeBytes(cpioNewc("./dir/", new byte[0], 0040755, 1700000000L, 2));
        out.writeBytes(cpioNewc(
                "./dir/nested.txt", "nested\n".getBytes(StandardCharsets.UTF_8),
                0100644, 1700000100L, 3));
        out.writeBytes(cpioNewc("./empty", new byte[0], 0100644, 1700000000L, 4));
        out.writeBytes(cpioNewc(
                "./link", "hello.txt".getBytes(StandardCharsets.UTF_8),
                0120777, 1700000000L, 5));
        out.writeBytes(cpioNewc("TRAILER!!!", new byte[0], 0, 0L, 0));
        return out.toByteArray();
    }

    private static void writeCpioFixtures(Path dir) throws Exception {
        Path cases = dir.resolve("cpio-cases");
        Files.createDirectories(cases);
        Path file = cases.resolve("basic.cpio");
        Files.write(file, buildCpioBasic());
        List<String> lines = archiveEntriesHeader(
                "CPIO newc entries read by original CpioFormatProvider (7-Zip binding)",
                "CpioFormatProvider/SevenZipJBindingROArchiveFile",
                "archives/cpio-cases/basic.cpio (deterministic archive built by Fixtures.java)");
        AbstractArchiveFile archive =
                new CpioFormatProvider().getFile(FileFactory.getFile(file.toString()));
        appendArchiveEntryRows(lines, "basic", archive);
        writeLines(dir.resolve("cpio_entries.tsv"), lines);
    }

    private record RpmTag(int tag, int type, byte[] data) {}

    private static RpmTag rpmStringTag(int tag, String value) {
        byte[] bytes = archiveJoinBytes(value.getBytes(StandardCharsets.UTF_8), new byte[]{0});
        return new RpmTag(tag, 6, bytes);
    }

    private static byte[] rpmHeader(List<RpmTag> tags, boolean padStore) throws Exception {
        List<RpmTag> sorted = new ArrayList<>(tags);
        sorted.sort(Comparator.comparingInt(RpmTag::tag));
        ByteArrayOutputStream store = new ByteArrayOutputStream();
        List<int[]> index = new ArrayList<>();
        for (RpmTag tag : sorted) {
            int offset = store.size();
            store.writeBytes(tag.data);
            index.add(new int[]{tag.tag, tag.type, offset, 1});
        }
        if (padStore) {
            while (store.size() % 8 != 0) {
                store.write(0);
            }
        }
        byte[] storeBytes = store.toByteArray();
        byte[] header = new byte[16 + index.size() * 16 + storeBytes.length];
        byte[] magic = new byte[]{
            (byte) 0x8e, (byte) 0xad, (byte) 0xe8, 0x01, 0, 0, 0, 0,
        };
        System.arraycopy(magic, 0, header, 0, magic.length);
        putBe32(header, 8, index.size());
        putBe32(header, 12, storeBytes.length);
        int position = 16;
        for (int[] entry : index) {
            putBe32(header, position, entry[0]);
            putBe32(header, position + 4, entry[1]);
            putBe32(header, position + 8, entry[2]);
            putBe32(header, position + 12, entry[3]);
            position += 16;
        }
        System.arraycopy(storeBytes, 0, header, position, storeBytes.length);
        return header;
    }

    private static byte[] rpmLead(String name, int arch) {
        byte[] lead = new byte[96];
        lead[0] = (byte) 0xed;
        lead[1] = (byte) 0xab;
        lead[2] = (byte) 0xee;
        lead[3] = (byte) 0xdb;
        lead[4] = 3;
        putBe16(lead, 8, arch);
        byte[] nameBytes = name.getBytes(StandardCharsets.US_ASCII);
        System.arraycopy(nameBytes, 0, lead, 10, Math.min(nameBytes.length, 65));
        putBe16(lead, 76, 1);
        putBe16(lead, 78, 5);
        return lead;
    }

    private static byte[] buildRpm(
            String leadName, int leadArch, List<RpmTag> tags, byte[] payload) throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.writeBytes(rpmLead(leadName, leadArch));
        out.writeBytes(rpmHeader(List.of(), true));
        out.writeBytes(rpmHeader(tags, true));
        out.writeBytes(payload);
        return out.toByteArray();
    }

    private static void writeRpmFixtures(Path dir) throws Exception {
        Path cases = dir.resolve("rpm-cases");
        Files.createDirectories(cases);
        String[] names = {"basic", "fallback"};
        byte[][] contents = {
            buildRpm(
                    "lead-1.0-1", 1,
                    List.of(
                            rpmStringTag(1000, "fixture-pkg"),
                            rpmStringTag(1001, "1.0"),
                            rpmStringTag(1002, "1"),
                            rpmStringTag(1022, "x86_64"),
                            rpmStringTag(1124, "cpio"),
                            rpmStringTag(1125, "gzip")),
                    buildCpioBasic()),
            buildRpm(
                    "fallback-pkg-2.0-3", 12,
                    List.of(
                            rpmStringTag(1124, "cpio"),
                            rpmStringTag(1125, "xz")),
                    "raw-payload-data".getBytes(StandardCharsets.US_ASCII)),
        };
        List<String> lines = archiveEntriesHeader(
                "RPM payload entries read by original RpmFormatProvider (7-Zip binding)",
                "RpmFormatProvider/SevenZipJBindingROArchiveFile",
                "archives/rpm-cases/<case_id>.rpm (deterministic packages built by Fixtures.java)");
        for (int i = 0; i < names.length; i++) {
            Path file = cases.resolve(names[i] + ".rpm");
            Files.write(file, contents[i]);
            AbstractArchiveFile archive =
                    new RpmFormatProvider().getFile(FileFactory.getFile(file.toString()));
            appendArchiveEntryRows(lines, names[i], archive);
        }
        writeLines(dir.resolve("rpm_entries.tsv"), lines);
    }

    private static void writeLstFixtures(Path dir) throws Exception {
        Path temp = Files.createTempDirectory("mc-fixtures-lst-");
        List<String> lines = archiveEntriesHeader(
                "LST entries read by original LstArchiveFile",
                "LstArchiveFile/LstArchiveEntryIterator/LstArchiveEntry",
                "archives/lst-cases/basic.lst template (first line <BASE>/ replaced by temporary base folder)");
        try {
            Path base = temp.resolve("base");
            Files.createDirectories(base.resolve("dir"));
            Files.write(base.resolve("hello.txt"), "hello lst\n".getBytes(StandardCharsets.UTF_8));
            Files.write(base.resolve("dir/nested.txt"), "nested\n".getBytes(StandardCharsets.UTF_8));
            Files.write(base.resolve("dir/long-name.txt"), isoPattern(3000));
            String template = Files.readString(dir.resolve("lst-cases/basic.lst"));
            Path list = temp.resolve("basic.lst");
            Files.writeString(list, template.replace("<BASE>", base.toString()));
            AbstractArchiveFile archive =
                    new LstFormatProvider().getFile(FileFactory.getFile(list.toString()));
            appendArchiveEntryRows(lines, "basic", archive);
        } finally {
            deleteRecursively(temp);
        }
        writeLines(dir.resolve("lst_entries.tsv"), lines);
    }


    // ------------------------------------------------------- 7z / rar (5.5)

    private static void writeSevenZipFixtures(Path dir) throws Exception {
        Path cases = dir.resolve("sevenz-cases");
        List<String> lines = archiveEntriesHeader(
                "7z entries read by original SevenZipFormatProvider (7-Zip binding)",
                "SevenZipFormatProvider/SevenZipJBindingROArchiveFile",
                "archives/sevenz-cases/*.7z (deterministic archives built by 7zz; see docs/fixtures/README.md)");
        String[][] caseFiles = {
            {"plain", "plain.7z", null},
            {"bzip2", "bzip2.7z", null},
            {"ppmd", "ppmd.7z", null},
            {"copy", "copy.7z", null},
            {"data_encrypted", "data_encrypted.7z", "secret"},
            {"headers_encrypted", "headers_encrypted.7z", "secret"},
            {"split", "split.7z.001", null},
        };
        for (String[] row : caseFiles) {
            Path file = cases.resolve(row[1]);
            AbstractArchiveFile archive =
                    new SevenZipFormatProvider().getFile(FileFactory.getFile(file.toString()));
            if (row[2] != null) {
                archive.setPassword(row[2]);
            }
            appendArchiveEntryRows(lines, row[0], archive);
        }
        writeLines(dir.resolve("sevenz_entries.tsv"), lines);
    }

    /** DOS-дата/время 2023-11-14 22:13:20 (`0x576eb1aa`). */
    private static final long RAR_DOS_TIME = 0x576eb1aaL;

    private static byte[] vint(long value) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        long rest = value;
        while (true) {
            int b = (int) (rest & 0x7f);
            rest >>>= 7;
            if (rest == 0) {
                out.write(b);
                return out.toByteArray();
            }
            out.write(b | 0x80);
        }
    }

    private static byte[] rar5Block(byte[] body) throws Exception {
        byte[] size = vint(body.length);
        CRC32 crc = new CRC32();
        crc.update(size);
        crc.update(body);
        long value = crc.getValue();
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write((int) (value & 0xff));
        out.write((int) ((value >> 8) & 0xff));
        out.write((int) ((value >> 16) & 0xff));
        out.write((int) ((value >> 24) & 0xff));
        out.writeBytes(size);
        out.writeBytes(body);
        return out.toByteArray();
    }

    private static byte[] rar5Header(
            int kind, byte[] typeBody, byte[] extra, Long dataSize, int headerFlags) throws Exception {
        int flags = headerFlags;
        if (extra.length > 0) {
            flags |= 0x0001;
        }
        if (dataSize != null) {
            flags |= 0x0002;
        }
        ByteArrayOutputStream body = new ByteArrayOutputStream();
        body.writeBytes(vint(kind));
        body.writeBytes(vint(flags));
        if (extra.length > 0) {
            body.writeBytes(vint(extra.length));
        }
        if (dataSize != null) {
            body.writeBytes(vint(dataSize));
        }
        body.writeBytes(typeBody);
        body.writeBytes(extra);
        return rar5Block(body.toByteArray());
    }

    private record Rar5Member(byte[] name, byte[] data, boolean directory, Long mtime) {}

    private static byte[] rar5MemberHeader(
            Rar5Member member, int headerFlags, long unpacked, long crc, int dataSize) throws Exception {
        int fileFlags = 0x0004;
        if (member.directory()) {
            fileFlags |= 0x0001;
        }
        if (member.mtime() != null) {
            fileFlags |= 0x0002;
        }
        ByteArrayOutputStream body = new ByteArrayOutputStream();
        body.writeBytes(vint(fileFlags));
        body.writeBytes(vint(unpacked));
        body.writeBytes(vint(0644));
        if (member.mtime() != null) {
            byte[] mtime = new byte[4];
            putLe32(mtime, 0, member.mtime().intValue());
            body.writeBytes(mtime);
        }
        byte[] crcBytes = new byte[4];
        putLe32(crcBytes, 0, (int) crc);
        body.writeBytes(crcBytes);
        body.writeBytes(vint(0));
        body.writeBytes(vint(1));
        body.writeBytes(vint(member.name().length));
        body.writeBytes(member.name());
        Long size = member.directory() ? null : Long.valueOf(dataSize);
        return rar5Header(2, body.toByteArray(), new byte[0], size, headerFlags);
    }

    private static byte[] buildRar5Archive(List<Rar5Member> members) throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.writeBytes("Rar!\u001a\u0007\u0001\u0000".getBytes(StandardCharsets.ISO_8859_1));
        out.writeBytes(rar5Header(1, vint(0), new byte[0], null, 0));
        for (Rar5Member member : members) {
            CRC32 crc = new CRC32();
            crc.update(member.data());
            out.writeBytes(rar5MemberHeader(
                    member, 0, member.data().length, crc.getValue(), member.data().length));
            out.writeBytes(member.data());
        }
        out.writeBytes(rar5Header(5, vint(0), new byte[0], null, 0));
        return out.toByteArray();
    }

    private record Rar4Member(byte[] name, byte[] data, int flags, int method) {}

    private static byte[] rar4Block(int kind, int flags, byte[] fields) throws Exception {
        int size = 7 + fields.length;
        ByteArrayOutputStream rest = new ByteArrayOutputStream();
        rest.write(kind);
        rest.write(flags & 0xff);
        rest.write((flags >> 8) & 0xff);
        rest.write(size & 0xff);
        rest.write((size >> 8) & 0xff);
        rest.writeBytes(fields);
        byte[] restBytes = rest.toByteArray();
        CRC32 crc = new CRC32();
        crc.update(restBytes);
        int crc16 = (int) (crc.getValue() & 0xffff);
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write(crc16 & 0xff);
        out.write((crc16 >> 8) & 0xff);
        out.writeBytes(restBytes);
        return out.toByteArray();
    }

    private static byte[] buildRar4Archive(List<Rar4Member> members) throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.writeBytes("Rar!\u001a\u0007\u0000".getBytes(StandardCharsets.ISO_8859_1));
        out.writeBytes(rar4Block(0x73, 0, new byte[6]));
        for (Rar4Member member : members) {
            byte[] fields = new byte[29 + member.name().length];
            putLe32(fields, 0, member.data().length);
            putLe32(fields, 4, member.data().length);
            fields[8] = 3;
            CRC32 crc = new CRC32();
            crc.update(member.data());
            int fileCrc = member.method() == 0x30 ? (int) crc.getValue() : 0;
            putLe32(fields, 9, fileCrc);
            putLe32(fields, 13, (int) RAR_DOS_TIME);
            fields[17] = 29;
            fields[18] = (byte) member.method();
            fields[19] = (byte) (member.name().length & 0xff);
            fields[20] = (byte) ((member.name().length >> 8) & 0xff);
            putLe32(fields, 21, 0100644);
            System.arraycopy(member.name(), 0, fields, 25, member.name().length);
            out.writeBytes(rar4Block(0x74, 0x8000 | member.flags(), fields));
            out.writeBytes(member.data());
        }
        out.writeBytes(rar4Block(0x7b, 0x4000, new byte[0]));
        return out.toByteArray();
    }

    private static void writeRarFixtures(Path dir) throws Exception {
        Path cases = dir.resolve("rar-cases");
        Files.createDirectories(cases);

        byte[] nested = "nested\n".getBytes(StandardCharsets.UTF_8);
        byte[] hello = "hello rar\n".getBytes(StandardCharsets.UTF_8);
        byte[] unicode = "привет\n".getBytes(StandardCharsets.UTF_8);
        Files.write(cases.resolve("rar4_store.rar"), buildRar4Archive(List.of(
                new Rar4Member("dir".getBytes(StandardCharsets.US_ASCII), new byte[0], 0x00e0, 0x30),
                new Rar4Member("dir\\nested.txt".getBytes(StandardCharsets.US_ASCII), nested, 0, 0x30),
                new Rar4Member("hello.txt".getBytes(StandardCharsets.US_ASCII), hello, 0, 0x30),
                new Rar4Member("empty.txt".getBytes(StandardCharsets.US_ASCII), new byte[0], 0, 0x30))));
        Files.write(cases.resolve("rar5_store.rar"), buildRar5Archive(List.of(
                new Rar5Member("dir".getBytes(StandardCharsets.UTF_8), new byte[0], true, null),
                new Rar5Member(
                        "dir/nested.txt".getBytes(StandardCharsets.UTF_8), nested, false, 1700000000L),
                new Rar5Member("hello.txt".getBytes(StandardCharsets.UTF_8), hello, false, 1700000000L),
                new Rar5Member("empty.txt".getBytes(StandardCharsets.UTF_8), new byte[0], false, 1700000000L),
                new Rar5Member(
                        "папка/файл.txt".getBytes(StandardCharsets.UTF_8), unicode, false, 1700000000L))));

        // Многотомный RAR5 (.part1.rar/.part2.rar): один файл, разбитый на два тома.
        byte[] pattern = "0123456789abcdefghij".getBytes(StandardCharsets.US_ASCII);
        byte[] big = new byte[pattern.length * 200];
        for (int i = 0; i < 200; i++) {
            System.arraycopy(pattern, 0, big, i * pattern.length, pattern.length);
        }
        int split = big.length / 2 + 3;
        byte[] firstPart = Arrays.copyOfRange(big, 0, split);
        byte[] secondPart = Arrays.copyOfRange(big, split, big.length);
        CRC32 firstCrc = new CRC32();
        firstCrc.update(firstPart);
        CRC32 wholeCrc = new CRC32();
        wholeCrc.update(big);
        Rar5Member firstMember = new Rar5Member(
                "dir/big.bin".getBytes(StandardCharsets.UTF_8), firstPart, false, 1700000000L);
        Rar5Member secondMember = new Rar5Member(
                "dir/big.bin".getBytes(StandardCharsets.UTF_8), secondPart, false, 1700000000L);

        ByteArrayOutputStream volume1 = new ByteArrayOutputStream();
        volume1.writeBytes("Rar!\u001a\u0007\u0001\u0000".getBytes(StandardCharsets.ISO_8859_1));
        volume1.writeBytes(rar5Header(1, vint(0x0001), new byte[0], null, 0));
        volume1.writeBytes(rar5MemberHeader(
                firstMember, 0x0010, big.length, firstCrc.getValue(), firstPart.length));
        volume1.writeBytes(firstPart);
        volume1.writeBytes(rar5Header(5, vint(0x0001), new byte[0], null, 0));
        Files.write(cases.resolve("rar5_multipart.part1.rar"), volume1.toByteArray());

        ByteArrayOutputStream volume2 = new ByteArrayOutputStream();
        volume2.writeBytes("Rar!\u001a\u0007\u0001\u0000".getBytes(StandardCharsets.ISO_8859_1));
        byte[] mainTypeBody = archiveJoinBytes(vint(0x0001 | 0x0002), vint(1));
        volume2.writeBytes(rar5Header(1, mainTypeBody, new byte[0], null, 0));
        volume2.writeBytes(rar5MemberHeader(
                secondMember, 0x0008, big.length, wholeCrc.getValue(), secondPart.length));
        volume2.writeBytes(secondPart);
        volume2.writeBytes(rar5Header(5, vint(0), new byte[0], null, 0));
        Files.write(cases.resolve("rar5_multipart.part2.rar"), volume2.toByteArray());

        List<String> lines = archiveEntriesHeader(
                "RAR entries read by original RarFormatProvider (junrar RAR4 / 7-Zip binding RAR5)",
                "RarFormatProvider/RarArchiveFile/SevenZipJBindingROArchiveFile",
                "archives/rar-cases/* (deterministic archives built by Fixtures.java + test archives of the unrar crate)");
        String[][] caseFiles = {
            {"rar4_store", "rar4_store.rar", null},
            {"rar5_store", "rar5_store.rar", null},
            {"rar5_multipart", "rar5_multipart.part1.rar", null},
            {"crypted", "crypted.rar", "unrar"},
            {"solid", "solid.rar", null},
            {"header_encrypted", "comment-hpw-password.rar", "password"},
            {"unicode", "unicode-entry.rar", null},
        };
        for (String[] row : caseFiles) {
            Path file = cases.resolve(row[1]);
            AbstractArchiveFile archive =
                    new RarFormatProvider().getFile(FileFactory.getFile(file.toString()));
            if (row[2] != null) {
                archive.setPassword(row[2]);
            }
            appendArchiveEntryRows(lines, row[0], archive);
        }
        writeLines(dir.resolve("rar_entries.tsv"), lines);
    }

    private static byte[] archiveJoinBytes(byte[] first, byte[] second) {
        byte[] result = new byte[first.length + second.length];
        System.arraycopy(first, 0, result, 0, first.length);
        System.arraycopy(second, 0, result, first.length, second.length);
        return result;
    }

    private static void writeArchiveFormats(Path out) throws Exception {
        int[] single = Archiver.getFormats(false);
        int[] many = Archiver.getFormats(true);
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: Archiver format tables and flags");
        lines.add(sourceHeader("com.mucommander.commons.file.archiver.Archiver"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: format_id name extension supports_many supports_comment supports_password in_single_formats in_many_formats");
        lines.add(String.join("\t",
                "format_id", "name", "extension", "supports_many", "supports_comment",
                "supports_password", "in_single_formats", "in_many_formats"));
        for (int id = 0; id < 8; id++) {
            boolean inSingle = false;
            for (int value : single) {
                if (value == id) {
                    inSingle = true;
                }
            }
            boolean inMany = false;
            for (int value : many) {
                if (value == id) {
                    inMany = true;
                }
            }
            lines.add(String.join("\t",
                    Integer.toString(id),
                    Archiver.getFormatName(id),
                    Archiver.getFormatExtension(id),
                    flag(Archiver.formatSupportsManyFiles(id)),
                    flag(Archiver.formatSupportsComment(id)),
                    flag(Archiver.formatSupportsPassword(id)),
                    flag(inSingle),
                    flag(inMany)));
        }
        writeLines(out, lines);
    }

    private static void writeArchiveNormalize(Path out) throws Exception {
        ProbeArchiver probe = new ProbeArchiver();
        String[][] cases = {
            {"plain_file", "dir/file.txt", "0"},
            {"backslashes", "dir\\sub\\file.txt", "0"},
            {"directory_no_slash", "dir/sub", "1"},
            {"directory_with_slash", "dir/sub/", "1"},
            {"directory_backslash", "dir\\sub", "1"},
            {"already_normalized", "top.txt", "0"},
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: Archiver.normalizePath");
        lines.add(sourceHeader("com.mucommander.commons.file.archiver.Archiver.normalizePath"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id path directory normalized");
        lines.add(String.join("\t", "case_id", "path", "directory", "normalized"));
        for (String[] row : cases) {
            boolean directory = "1".equals(row[2]);
            lines.add(String.join("\t",
                    row[0], escapeField(row[1]), row[2], escapeField(probe.normalize(row[1], directory))));
        }
        writeLines(out, lines);
    }

    private static void writeArchiveEntries(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: ArchiveEntry attributes, name, depth, permissions and equality");
        lines.add(sourceHeader("com.mucommander.commons.file.archive.ArchiveEntry"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id path directory date size exists perm_int perm_mask owner group symlink link_target name depth equals_slash equals_other");
        lines.add(String.join("\t",
                "case_id", "path", "directory", "date", "size", "exists", "perm_int",
                "perm_mask", "owner", "group", "symlink", "link_target", "name", "depth",
                "equals_slash", "equals_other"));

        List<ArchiveEntry> entries = new ArrayList<>();
        ArchiveEntry plain = new ArchiveEntry("top.txt", false, 1700000000000L, 42, true);
        entries.add(plain);
        entries.add(new ArchiveEntry("dir/", true, 1700000001000L, 0, true));
        entries.add(new ArchiveEntry("dir/sub/file.bin", false, 10, -1, false));
        ArchiveEntry custom = new ArchiveEntry("custom.txt", false, 5, 6, true);
        custom.setPermissions(new SimpleFilePermissions(0640));
        custom.setOwner("alice");
        custom.setGroup("staff");
        custom.setSymlink(true);
        custom.setLinkTarget("target.txt");
        custom.setDate(7);
        custom.setSize(8);
        custom.setPath("renamed/custom.txt");
        entries.add(custom);
        entries.add(new ArchiveEntry("папка/файл.txt", false, 0, 0, true));
        entries.add(new ArchiveEntry("a//b", false, 0, 0, true));
        entries.add(new ArchiveEntry("./a", false, 0, 0, true));

        int index = 0;
        for (ArchiveEntry entry : entries) {
            String slashPath = entry.getPath() + "/";
            boolean equalsSlash = entry.equals(new ArchiveEntry(slashPath, entry.isDirectory(), 0, 0, true));
            boolean equalsOther = entry.equals(new ArchiveEntry("other", false, 0, 0, true));
            FilePermissions permissions = entry.getPermissions();
            lines.add(String.join("\t",
                    "e" + index,
                    escapeField(entry.getPath()),
                    flag(entry.isDirectory()),
                    Long.toString(entry.getDate()),
                    Long.toString(entry.getSize()),
                    flag(entry.exists()),
                    optimalInt(permissions.getIntValue()),
                    optimalInt(permissions.getMask().getIntValue()),
                    entry.getOwner() == null ? "-" : escapeField(entry.getOwner()),
                    entry.getGroup() == null ? "-" : escapeField(entry.getGroup()),
                    flag(entry.isSymlink()),
                    entry.getLinkTarget() == null ? "-" : escapeField(entry.getLinkTarget()),
                    escapeField(entry.getName()),
                    Integer.toString(entry.getDepth()),
                    flag(equalsSlash),
                    flag(equalsOther)));
            index++;
        }
        writeLines(out, lines);
    }

    private static String optimalInt(int value) {
        return octal4(value);
    }

    private static void writeArchiveTree(Path dir) throws Exception {
        ArchiveEntryTree tree = new ArchiveEntryTree();
        ArchiveEntry[] entries = {
            new ArchiveEntry("dir/hello.txt", false, 10, 2, true),
            new ArchiveEntry("dir/sub/deep.txt", false, 20, 3, true),
            new ArchiveEntry("dir/", true, 99, 0, false),
            new ArchiveEntry("top.txt", false, 30, 1, true),
            new ArchiveEntry("dup.txt", false, 40, 4, true),
            new ArchiveEntry("dup.txt", false, 41, 5, true),
            new ArchiveEntry("ghost/child.txt", false, 50, 6, true),
        };
        for (ArchiveEntry entry : entries) {
            tree.addArchiveEntry(entry);
        }

        List<String> nodes = new ArrayList<>();
        nodes.add("# fixture: ArchiveEntryTree nodes after adding fixed entries (pre-order)");
        nodes.add(sourceHeader("com.mucommander.commons.file.archive.ArchiveEntryTree"));
        nodes.add("# regenerated_by: scripts/gen-fixtures.sh");
        nodes.add("# columns: path directory exists date size");
        nodes.add(String.join("\t", "path", "directory", "exists", "date", "size"));
        appendTreeNodes(tree, nodes);
        writeLines(dir.resolve("tree_nodes.tsv"), nodes);

        String[] probes = {
            "", "/", "dir", "dir/", "dir/hello.txt", "dir/sub", "dir/sub/",
            "dir/sub/deep.txt", "top.txt", "dup.txt", "ghost", "ghost/child.txt",
            "missing", "dir/missing",
        };
        List<String> found = new ArrayList<>();
        found.add("# fixture: ArchiveEntryTree.findEntryNode probes");
        found.add(sourceHeader("com.mucommander.commons.file.archive.ArchiveEntryTree.findEntryNode"));
        found.add("# regenerated_by: scripts/gen-fixtures.sh");
        found.add("# columns: probe found_path directory date size ('-' when not found)");
        found.add(String.join("\t", "probe", "found_path", "directory", "date", "size"));
        for (String probe : probes) {
            DefaultMutableTreeNode node = tree.findEntryNode(probe);
            Object user = node == null ? null : node.getUserObject();
            if (user instanceof ArchiveEntry entry) {
                found.add(String.join("\t",
                        escapeField(probe),
                        escapeField(entry.getPath()),
                        flag(entry.isDirectory()),
                        Long.toString(entry.getDate()),
                        Long.toString(entry.getSize())));
            } else {
                found.add(String.join("\t", escapeField(probe), "-", "-", "-", "-"));
            }
        }
        writeLines(dir.resolve("tree_find.tsv"), found);
    }

    private static void appendTreeNodes(DefaultMutableTreeNode node, List<String> lines) {
        for (int i = 0; i < node.getChildCount(); i++) {
            DefaultMutableTreeNode child = (DefaultMutableTreeNode) node.getChildAt(i);
            ArchiveEntry entry = (ArchiveEntry) child.getUserObject();
            lines.add(String.join("\t",
                    escapeField(entry.getPath()),
                    flag(entry.isDirectory()),
                    flag(entry.exists()),
                    Long.toString(entry.getDate()),
                    Long.toString(entry.getSize())));
            appendTreeNodes(child, lines);
        }
    }

    // ---------------------------------------------------------------- conf

    private static void generateConf(Path dir) throws Exception {
        writeConfValues(dir.resolve("values.tsv"));
        writeConfOperations(dir.resolve("operations.tsv"));
        writeConfIo(dir);
    }

    private static final class ConfDumpBuilder implements ConfigurationBuilder {
        private final Deque<String> sections = new ArrayDeque<>();
        private final TreeMap<String, String> variables = new TreeMap<>();

        @Override
        public void startConfiguration() {}

        @Override
        public void endConfiguration() {}

        @Override
        public void startSection(String name) {
            sections.addLast(name);
        }

        @Override
        public void endSection(String name) {
            sections.removeLast();
        }

        @Override
        public void addVariable(String name, String value) {
            String full = sections.isEmpty()
                    ? name
                    : String.join(".", sections) + "." + name;
            variables.put(full, value);
        }

        String dump() {
            if (variables.isEmpty()) {
                return "<empty>";
            }
            List<String> parts = new ArrayList<>();
            for (var entry : variables.entrySet()) {
                parts.add(entry.getKey() + "=" + entry.getValue());
            }
            return String.join("|", parts);
        }
    }

    private static String confDump(Configuration conf) throws Exception {
        ConfDumpBuilder builder = new ConfDumpBuilder();
        conf.write(builder);
        return builder.dump();
    }

    private static void writeXmlFixture(Path file, String xml) throws Exception {
        Path parent = file.getParent();
        if (parent != null) {
            Files.createDirectories(parent);
        }
        Files.writeString(file, xml, StandardCharsets.UTF_8);
    }

    private static void writeConfIo(Path dir) throws Exception {
        Path xmlDir = dir.resolve("xml");
        Files.createDirectories(xmlDir);

        StringWriter sw = new StringWriter();
        XmlConfigurationWriter writer = new XmlConfigurationWriter(sw, "prefs");
        writer.startConfiguration();
        writer.addVariable("emoji", "😀");
        writer.addVariable("esc", "hello & <world> \"q\" 'x' > end");
        writer.addVariable("top", "value");
        writer.addVariable("ws", "line1\nline2\ttab\rprod");
        writer.startSection("a");
        writer.addVariable("x", "пробел");
        writer.startSection("b");
        writer.addVariable("c", "1");
        writer.addVariable("d", "data");
        writer.endSection("b");
        writer.endSection("a");
        writer.endConfiguration();
        writeXmlFixture(xmlDir.resolve("basic.xml"), sw.toString());

        sw = new StringWriter();
        writer = new XmlConfigurationWriter(sw, "preferences");
        writer.startConfiguration();
        writer.endConfiguration();
        writeXmlFixture(xmlDir.resolve("empty.xml"), sw.toString());

        sw = new StringWriter();
        writer = new XmlConfigurationWriter(sw, "prefs");
        writer.startConfiguration();
        writer.startSection("empty");
        writer.endSection("empty");
        writer.addVariable("emptyval", "");
        writer.endConfiguration();
        writeXmlFixture(xmlDir.resolve("empty_items.xml"), sw.toString());

        writeConfXmlReader(dir.resolve("xml_reader.tsv"));
        writeConfPropertiesReader(dir.resolve("properties_reader.tsv"));
        writeConfPropertiesWriter(dir.resolve("properties_writer.tsv"));
    }

    private static void writeConfXmlReader(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: mc-conf XML reader semantics");
        lines.add(sourceHeader("Configuration.read, XmlConfigurationReader"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id input result (escaped: \\\\, \\t, \\n, \\r)");
        lines.add("# result: '<empty>' or sorted key=value pairs separated by '|'; err = read error");
        lines.add(String.join("\t", "case_id", "input", "result"));

        String[][] cases = {
            {"simple_xml",
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n"
                    + "<prefs>\n    <top>value</top>\n    <a>\n        <x>пробел</x>\n"
                    + "        <b>\n            <c>1</c>\n"
                    + "            <d>hello &amp; &lt;world&gt; \"q\" 'x'</d>\n"
                    + "        </b>\n    </a>\n</prefs>\n"},
            {"empty_root", "<prefs/>"},
            {"empty_root_pair", "<prefs></prefs>"},
            {"mixed_text", "<prefs>ignored<a>text<b>1</b>more</a></prefs>"},
            {"attributes", "<prefs><a x=\"1\" y='2'>v</a></prefs>"},
            {"attribute_entities", "<prefs><a x=\"&lt;&amp;&#65;\">v</a></prefs>"},
            {"cdata", "<prefs><a><![CDATA[<x> & y]]></a></prefs>"},
            {"cdata_empty", "<prefs><a><![CDATA[]]></a></prefs>"},
            {"entities", "<prefs><a>&#65;&#x42;&apos;&quot;</a></prefs>"},
            {"whitespace_trim", "<prefs><a>  x  </a><b>   </b><c></c></prefs>"},
            {"nbsp_kept", "<prefs><a>\u00A0</a></prefs>"},
            {"multiline_trim", "<prefs><a>\n  multiline\n  value\n</a></prefs>"},
            {"crlf", "<prefs><a>line1\r\nline2\rline3</a></prefs>"},
            {"nested_empty", "<prefs><a><b/></a></prefs>"},
            {"duplicate", "<prefs><a>1</a><a>2</a></prefs>"},
            {"nested_duplicate", "<prefs><a><b>1</b></a><a><c>2</c></a></prefs>"},
            {"comment", "<prefs><!-- c --><a>1</a></prefs>"},
            {"trailing_comment", "<prefs><a>1</a></prefs><!--after-->"},
            {"doctype", "<!DOCTYPE prefs><prefs><a>1</a></prefs>"},
            {"doctype_internal", "<!DOCTYPE prefs [ <!ELEMENT prefs ANY> ]><prefs><a>1</a></prefs>"},
            {"pi", "<?xml version=\"1.0\"?><?pi data?><prefs><a>1</a><?inside?></prefs>"},
            {"root_text_ignored", "<prefs>root text</prefs>"},
            {"root_text_and_child", "<prefs>root text<a>1</a></prefs>"},
            {"text_around_children", "<prefs><a>before<b>1</b>after</a></prefs>"},
            {"var_and_section_same_name", "<prefs><a>1</a><a><b>2</b></a></prefs>"},
            {"self_closing_mixed", "<prefs><a/><b><c/>1</b></prefs>"},
            {"nested_three", "<prefs><a><b><c><d>deep</d></c></b></a></prefs>"},
            {"trailing_text_error", "<prefs/>text"},
            {"multiple_roots_error", "<prefs/><prefs/>"},
            {"bom_error", "\uFEFF<prefs><a>1</a></prefs>"},
            {"mismatched_error", "<prefs><a>1</b></prefs>"},
            {"unclosed_error", "<prefs><a>1</prefs>"},
            {"text_prolog_error", "hello<prefs/>"},
            {"unknown_entity_error", "<prefs><a>&nbsp;</a></prefs>"},
            {"invalid_attr_error", "<prefs><a x=\"<\"/></prefs>"},
            {"invalid_char_ref_error", "<prefs><a>&#0;</a></prefs>"},
            {"empty_error", ""},
        };
        for (String[] c : cases) {
            String result;
            try {
                Configuration conf = new Configuration();
                conf.read(new StringReader(c[1]));
                result = confDump(conf);
            } catch (Exception e) {
                result = "err";
            }
            lines.add(c[0] + "\t" + escapeField(c[1]) + "\t" + escapeField(result));
        }
        writeLines(out, lines);
    }

    private static String propertiesDump(String input) {
        try {
            Properties props = new Properties();
            props.load(new StringReader(input));
            TreeSet<String> keys = new TreeSet<>(props.stringPropertyNames());
            if (keys.isEmpty()) {
                return "<empty>";
            }
            List<String> parts = new ArrayList<>();
            for (String key : keys) {
                parts.add(key + "=" + props.getProperty(key));
            }
            return String.join("|", parts);
        } catch (Exception e) {
            return "err";
        }
    }

    private static void writeConfPropertiesReader(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: Java Properties.load(Reader) semantics");
        lines.add(sourceHeader("java.util.Properties.load(Reader)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id input result (escaped: \\\\, \\t, \\n, \\r)");
        lines.add("# result: '<empty>' or sorted key=value pairs separated by '|'; err = load error");
        lines.add(String.join("\t", "case_id", "input", "result"));

        String[][] cases = {
            {"simple", "a=1\nb=2\n"},
            {"comments_ws", "  # comment\n ! comment2\n\na : b\nc d\ne\\ f= v\\ with\\ space\n"},
            {"continuation", "a=1\\\n   2\nb=3\n"},
            {"double_backslash", "a=1\\\\\nb=2\n"},
            {"escapes", "a\\u0041=\\u0416\\t\\n\\r\\f\n"},
            {"line_endings", "a=1\r\nb=2\rb=3\n"},
            {"key_only", "a\n"},
            {"sep_only", ":v\n=\n"},
            {"duplicate", "a=1\na=2\n"},
            {"unknown_escape", "a\\q=b\\z\n"},
            {"malformed_unicode", "a=\\u12\nerror\n"},
            {"malformed_unicode_hex", "a=\\u00ZZ\n"},
            {"emoji", "a=\\uD83D\\uDE00\n"},
            {"spaces", "  a  =  b  \n"},
            {"multi_continuation", "a\\\n\\\nb=1\n"},
            {"trailing_backslash_eof", "a=1\\"},
            {"escaped_comment_chars", "\\#notcomment=1\n!not=2\n"},
            {"value_space", "a=foo\\ bar\n"},
            {"value_seps", "a=b\\:c\\=d\n"},
            {"blank_continuation", "a=1\\\n\nb=2\n"},
            {"comment_continuation", "# comment\\\nstill comment\na=1\n"},
            {"cont_comment", "a=1\\\n# not comment\n"},
            {"raw_unicode", "ключ=значение\n"},
            {"bom", "\uFEFFa=1\n"},
            {"dotted", "a.b.c=1\n"},
            {"empty_input", ""},
            {"only_comments", "#x\n!y\n\n  \n"},
            {"ff_only", "\f\ta=1\f\n"},
            {"no_newline", "a=1"},
            {"colon_empty", ":\n"},
            {"space_after_colon", "a :\t v\n"},
            {"lone_cr", "a=1\rb=2\n"},
        };
        for (String[] c : cases) {
            lines.add(c[0] + "\t" + escapeField(c[1]) + "\t"
                    + escapeField(propertiesDump(c[1])));
        }
        writeLines(out, lines);
    }

    private static String propertiesStoreLine(String key, String value) throws Exception {
        Properties props = new Properties();
        props.setProperty(key, value);
        StringWriter sw = new StringWriter();
        props.store(sw, "");
        String line = null;
        for (String candidate : sw.toString().split("\n", -1)) {
            if (candidate.startsWith("#") || candidate.isEmpty()) {
                continue;
            }
            if (line != null) {
                throw new IllegalStateException("multiple property lines for " + key);
            }
            line = candidate;
        }
        if (line == null) {
            throw new IllegalStateException("no property line for " + key);
        }
        return line;
    }

    private static void writeConfPropertiesWriter(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: Java Properties.store(Writer) escaping (comment/date lines stripped)");
        lines.add(sourceHeader("java.util.Properties.store(Writer)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id key value line (escaped: \\\\, \\t, \\n, \\r)");
        lines.add("# line: one stored entry without trailing newline");
        lines.add(String.join("\t", "case_id", "key", "value", "line"));

        String[][] cases = {
            {"simple", "key", "value"},
            {"spaces", "a b", " c d "},
            {"separators", "a=b:c#d!e", "x=y:z#w!v"},
            {"tab_newline", "tab\tkey", "line1\nline2\t\r\f"},
            {"backslash", "back\\slash", "back\\slash"},
            {"unicode", "юникод", "значение"},
            {"empty", "", ""},
            {"leading_space", " leading", "trailing "},
            {"emoji", "emoji😀", "emoji😀"},
        };
        for (String[] c : cases) {
            String line = propertiesStoreLine(c[1], c[2]);
            lines.add(c[0] + "\t" + escapeField(c[1]) + "\t"
                    + escapeField(c[2]) + "\t" + escapeField(line));
        }
        writeLines(out, lines);
    }

    private static void addValueRow(List<String> lines, String id, String kind, String input,
            String separator, String result) {
        lines.add(String.join("\t", id, kind, input, separator, result));
    }

    private static String parseIntCase(Configuration conf, String name) {
        try {
            return Integer.toString(conf.getIntegerVariable(name));
        } catch (NumberFormatException e) {
            return "err";
        }
    }

    private static String parseLongCase(Configuration conf, String name) {
        try {
            return Long.toString(conf.getLongVariable(name));
        } catch (NumberFormatException e) {
            return "err";
        }
    }

    private static String parseFloatCase(Configuration conf, String name) {
        try {
            float value = conf.getFloatVariable(name);
            conf.setVariable("out", value);
            return conf.getVariable("out");
        } catch (NumberFormatException e) {
            return "err";
        }
    }

    private static String parseDoubleCase(Configuration conf, String name) {
        try {
            double value = conf.getDoubleVariable(name);
            conf.setVariable("out", value);
            return conf.getVariable("out");
        } catch (NumberFormatException e) {
            return "err";
        }
    }

    private static String joinTokens(ValueList list) {
        return list.isEmpty() ? "<empty>" : String.join("|", list);
    }

    private static void writeConfValues(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: mc-conf value conversions and formatting");
        lines.add(sourceHeader("Configuration, ValueList"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id kind input separator result");
        lines.add("# markers: <empty> = empty list/string result, err = parse error; input is raw (empty field allowed)");
        lines.add(String.join("\t", "case_id", "kind", "input", "separator", "result"));

        addValueRow(lines, "int_parse_zero", "int_parse", "0", "-", parseIntCase(setVariable("v", "0"), "v"));
        addValueRow(lines, "int_parse_positive", "int_parse", "42", "-", parseIntCase(setVariable("v", "42"), "v"));
        addValueRow(lines, "int_parse_negative", "int_parse", "-7", "-", parseIntCase(setVariable("v", "-7"), "v"));
        addValueRow(lines, "int_parse_plus", "int_parse", "+5", "-", parseIntCase(setVariable("v", "+5"), "v"));
        addValueRow(lines, "int_parse_leading_zero", "int_parse", "007", "-", parseIntCase(setVariable("v", "007"), "v"));
        addValueRow(lines, "int_parse_space", "int_parse", " 5", "-", parseIntCase(setVariable("v", " 5"), "v"));
        addValueRow(lines, "int_parse_bad", "int_parse", "abc", "-", parseIntCase(setVariable("v", "abc"), "v"));
        addValueRow(lines, "int_parse_overflow", "int_parse", "2147483648", "-",
                parseIntCase(setVariable("v", "2147483648"), "v"));
        addValueRow(lines, "int_missing", "int_missing", "-", "-", parseIntCase(new Configuration(), "v"));

        addValueRow(lines, "long_parse_max", "long_parse", "9223372036854775807", "-",
                parseLongCase(setVariable("v", "9223372036854775807"), "v"));
        addValueRow(lines, "long_parse_negative", "long_parse", "-42", "-",
                parseLongCase(setVariable("v", "-42"), "v"));
        addValueRow(lines, "long_parse_overflow", "long_parse", "9223372036854775808", "-",
                parseLongCase(setVariable("v", "9223372036854775808"), "v"));
        addValueRow(lines, "long_parse_bad", "long_parse", "abc", "-",
                parseLongCase(setVariable("v", "abc"), "v"));
        addValueRow(lines, "long_missing", "long_missing", "-", "-", parseLongCase(new Configuration(), "v"));

        addValueRow(lines, "float_parse_decimal", "float_parse", "10.5", "-",
                parseFloatCase(setVariable("v", "10.5"), "v"));
        addValueRow(lines, "float_parse_negative", "float_parse", "-0.25", "-",
                parseFloatCase(setVariable("v", "-0.25"), "v"));
        addValueRow(lines, "float_parse_exponent", "float_parse", "1.5e3", "-",
                parseFloatCase(setVariable("v", "1.5e3"), "v"));
        addValueRow(lines, "float_parse_nan", "float_parse", "NaN", "-",
                parseFloatCase(setVariable("v", "NaN"), "v"));
        addValueRow(lines, "float_parse_infinity", "float_parse", "Infinity", "-",
                parseFloatCase(setVariable("v", "Infinity"), "v"));
        addValueRow(lines, "float_parse_neg_infinity", "float_parse", "-Infinity", "-",
                parseFloatCase(setVariable("v", "-Infinity"), "v"));
        addValueRow(lines, "float_parse_bad", "float_parse", "abc", "-",
                parseFloatCase(setVariable("v", "abc"), "v"));
        addValueRow(lines, "float_parse_space", "float_parse", " 1.5", "-",
                parseFloatCase(setVariable("v", " 1.5"), "v"));
        addValueRow(lines, "float_missing", "float_missing", "-", "-",
                parseFloatCase(new Configuration(), "v"));

        addValueRow(lines, "double_parse_decimal", "double_parse", "10.5", "-",
                parseDoubleCase(setVariable("v", "10.5"), "v"));
        addValueRow(lines, "double_parse_negative", "double_parse", "-0.25", "-",
                parseDoubleCase(setVariable("v", "-0.25"), "v"));
        addValueRow(lines, "double_parse_exponent", "double_parse", "1.5e3", "-",
                parseDoubleCase(setVariable("v", "1.5e3"), "v"));
        addValueRow(lines, "double_parse_nan", "double_parse", "NaN", "-",
                parseDoubleCase(setVariable("v", "NaN"), "v"));
        addValueRow(lines, "double_parse_neg_infinity", "double_parse", "-Infinity", "-",
                parseDoubleCase(setVariable("v", "-Infinity"), "v"));
        addValueRow(lines, "double_parse_bad", "double_parse", "abc", "-",
                parseDoubleCase(setVariable("v", "abc"), "v"));
        addValueRow(lines, "double_missing", "double_missing", "-", "-",
                parseDoubleCase(new Configuration(), "v"));

        for (String input : new String[] {"0", "1", "10.5", "-0.25", "NaN", "Infinity", "-Infinity"}) {
            Configuration conf = new Configuration();
            conf.setVariable("v", Float.parseFloat(input));
            String id = "float_format_" + input.toLowerCase().replace(".", "_").replace("-", "neg_");
            addValueRow(lines, id, "float_format", input, "-", conf.getVariable("v"));
        }
        for (String input : new String[] {"0", "1", "10.5", "-0.25", "NaN", "Infinity", "-Infinity"}) {
            Configuration conf = new Configuration();
            conf.setVariable("v", Double.parseDouble(input));
            String id = "double_format_" + input.toLowerCase().replace(".", "_").replace("-", "neg_");
            addValueRow(lines, id, "double_format", input, "-", conf.getVariable("v"));
        }

        addValueRow(lines, "bool_parse_true", "bool_parse", "true", "-",
                Boolean.toString(setVariable("v", "true").getBooleanVariable("v")));
        addValueRow(lines, "bool_parse_false", "bool_parse", "false", "-",
                Boolean.toString(setVariable("v", "false").getBooleanVariable("v")));
        addValueRow(lines, "bool_parse_upper", "bool_parse", "TRUE", "-",
                Boolean.toString(setVariable("v", "TRUE").getBooleanVariable("v")));
        addValueRow(lines, "bool_parse_one", "bool_parse", "1", "-",
                Boolean.toString(setVariable("v", "1").getBooleanVariable("v")));
        addValueRow(lines, "bool_parse_padded", "bool_parse", " true", "-",
                Boolean.toString(setVariable("v", " true").getBooleanVariable("v")));
        addValueRow(lines, "bool_parse_trailing", "bool_parse", "true ", "-",
                Boolean.toString(setVariable("v", "true ").getBooleanVariable("v")));
        addValueRow(lines, "bool_missing", "bool_missing", "-", "-",
                Boolean.toString(new Configuration().getBooleanVariable("v")));
        addValueRow(lines, "bool_format_true", "bool_format", "true", "-",
                formattedBool(true));
        addValueRow(lines, "bool_format_false", "bool_format", "false", "-",
                formattedBool(false));

        addValueRow(lines, "list_split_plain", "list_split", "1,2,3,4", ",", joinTokens(new ValueList("1,2,3,4", ",")));
        addValueRow(lines, "list_split_double_delims", "list_split", "a,,b", ",", joinTokens(new ValueList("a,,b", ",")));
        addValueRow(lines, "list_split_edges", "list_split", ",a,", ",", joinTokens(new ValueList(",a,", ",")));
        addValueRow(lines, "list_split_spaces", "list_split", " a , b ", ",", joinTokens(new ValueList(" a , b ", ",")));
        addValueRow(lines, "list_split_char_set", "list_split", "a - b", " - ", joinTokens(new ValueList("a - b", " - ")));
        addValueRow(lines, "list_split_empty_sep", "list_split", "abc", "", joinTokens(new ValueList("abc", "")));
        addValueRow(lines, "list_split_empty_data", "list_split", "", ",", joinTokens(new ValueList("", ",")));
        addValueRow(lines, "list_split_multi_delims", "list_split", "a;b:c", ";:", joinTokens(new ValueList("a;b:c", ";:")));

        addValueRow(lines, "list_join_plain", "list_join", "a|b|c", ";", joinValues("a|b|c", ";"));
        addValueRow(lines, "list_join_single", "list_join", "one", ";", joinValues("one", ";"));
        addValueRow(lines, "list_join_empty", "list_join", "<empty>", ";", joinValues("<empty>", ";"));
        addValueRow(lines, "list_join_spaces", "list_join", "a|b", " - ", joinValues("a|b", " - "));

        writeLines(out, lines);
    }

    private static Configuration setVariable(String name, String value) {
        Configuration conf = new Configuration();
        conf.setVariable(name, value);
        return conf;
    }

    private static String formattedBool(boolean value) {
        Configuration conf = new Configuration();
        conf.setVariable("v", value);
        return conf.getVariable("v");
    }

    private static String joinValues(String joined, String separator) {
        List<String> values = "<empty>".equals(joined)
                ? new ArrayList<>()
                : Arrays.asList(joined.split("\\|"));
        String result = ValueList.toString(values, separator);
        return result.isEmpty() ? "<empty>" : result;
    }

    private static final class EventRecorder implements ConfigurationListener {
        private final List<String> events = new ArrayList<>();

        @Override
        public void configurationChanged(ConfigurationEvent event) {
            events.add(describeEvent(event));
        }

        private void record(List<String> lines, String step, String result) {
            String drained = events.isEmpty() ? "-" : String.join("|", events);
            events.clear();
            lines.add(String.join("\t", step, result, drained));
        }

        private static String describeEvent(ConfigurationEvent event) {
            return event.getVariable() + "=" + describeValue(event.getValue());
        }
    }

    private static String describeValue(String value) {
        if (value == null) {
            return "<none>";
        }
        return value.isEmpty() ? "<empty>" : value;
    }

    private static String getIntOrErr(Configuration conf, String name) {
        try {
            return Integer.toString(conf.getIntegerVariable(name));
        } catch (NumberFormatException e) {
            return "err";
        }
    }

    private static String getLongOrErr(Configuration conf, String name) {
        try {
            return Long.toString(conf.getLongVariable(name));
        } catch (NumberFormatException e) {
            return "err";
        }
    }

    private static String getFloatOrErr(Configuration conf, String name) {
        try {
            return Float.toString(conf.getFloatVariable(name));
        } catch (NumberFormatException e) {
            return "err";
        }
    }

    private static String getDoubleOrErr(Configuration conf, String name) {
        try {
            return Double.toString(conf.getDoubleVariable(name));
        } catch (NumberFormatException e) {
            return "err";
        }
    }

    private static void writeConfOperations(Path out) throws Exception {
        Configuration conf = new Configuration();
        EventRecorder recorder = new EventRecorder();
        conf.addConfigurationListener(recorder);

        List<String> lines = new ArrayList<>();
        lines.add("# fixture: mc-conf Configuration operations and events");
        lines.add(sourceHeader("Configuration, ConfigurationEvent, ConfigurationListener"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: step result events");
        lines.add("# events: name=value separated by '|', '-' = none, <none> = deleted, <empty> = empty value");
        lines.add(String.join("\t", "step", "result", "events"));

        recorder.record(lines, "set_nested", Boolean.toString(conf.setVariable("a.b.c", "1")));
        recorder.record(lines, "get_nested", describeValue(conf.getVariable("a.b.c")));
        recorder.record(lines, "set_nested_same", Boolean.toString(conf.setVariable("a.b.c", "1")));
        recorder.record(lines, "set_nested_changed", Boolean.toString(conf.setVariable("a.b.c", "2")));
        recorder.record(lines, "get_missing", describeValue(conf.getVariable("a.b.missing")));
        recorder.record(lines, "set_blank_missing", Boolean.toString(conf.setVariable("a.b.blank", "   ")));
        recorder.record(lines, "set_blank_missing_empty", Boolean.toString(conf.setVariable("a.b.blank", "")));
        recorder.record(lines, "set_drop", Boolean.toString(conf.setVariable("a.b.drop", "x")));
        recorder.record(lines, "set_drop_blank", Boolean.toString(conf.setVariable("a.b.drop", "")));
        recorder.record(lines, "get_drop", describeValue(conf.getVariable("a.b.drop")));
        recorder.record(lines, "remove_drop", describeValue(conf.removeVariable("a.b.drop")));
        recorder.record(lines, "set_drop2", Boolean.toString(conf.setVariable("a.b.drop2", "y")));
        recorder.record(lines, "remove_drop2", describeValue(conf.removeVariable("a.b.drop2")));
        conf.renameVariable("a.b.c", "x.y");
        recorder.record(lines, "rename", "-");
        recorder.record(lines, "get_old_after_rename", describeValue(conf.getVariable("a.b.c")));
        recorder.record(lines, "get_new_after_rename", describeValue(conf.getVariable("x.y")));
        recorder.record(lines, "remove_new", describeValue(conf.removeVariable("x.y")));
        recorder.record(lines, "remove_new_again", describeValue(conf.removeVariable("x.y")));
        recorder.record(lines, "set_dotted_edge", Boolean.toString(conf.setVariable("..w..v.", "7")));
        recorder.record(lines, "get_dotted_edge", describeValue(conf.getVariable("w.v")));
        recorder.record(lines, "get_dotted_edge_alt", describeValue(conf.getVariable("w..v")));
        recorder.record(lines, "get_or_set_string_missing", describeValue(conf.getVariable("p.q", "def")));
        recorder.record(lines, "get_or_set_string_existing", describeValue(conf.getVariable("p.q", "other")));
        recorder.record(lines, "get_or_set_string_blank", describeValue(conf.getVariable("p.blank", "")));
        recorder.record(lines, "get_blank_after", describeValue(conf.getVariable("p.blank")));
        recorder.record(lines, "get_or_set_int_missing", Integer.toString(conf.getVariable("n.int", 0)));
        recorder.record(lines, "get_int_existing", getIntOrErr(conf, "n.int"));
        recorder.record(lines, "set_badint", Boolean.toString(conf.setVariable("badint", "abc")));
        recorder.record(lines, "get_int_invalid", getIntOrErr(conf, "badint"));
        recorder.record(lines, "get_or_set_long_missing", Long.toString(conf.getVariable("n.long", 15L)));
        recorder.record(lines, "get_long_existing", getLongOrErr(conf, "n.long"));
        recorder.record(lines, "set_float", Boolean.toString(conf.setVariable("n.float", -0.25f)));
        recorder.record(lines, "get_float", getFloatOrErr(conf, "n.float"));
        recorder.record(lines, "get_or_set_float_missing",
                Float.toString(conf.getVariable("n.float2", 10.5f)));
        recorder.record(lines, "set_double", Boolean.toString(conf.setVariable("n.double", 1.0d)));
        recorder.record(lines, "get_double", getDoubleOrErr(conf, "n.double"));
        recorder.record(lines, "get_or_set_double_missing",
                Double.toString(conf.getVariable("n.double2", 15.5d)));
        recorder.record(lines, "get_or_set_bool_missing",
                Boolean.toString(conf.getVariable("n.bool", true)));
        recorder.record(lines, "get_bool_existing", Boolean.toString(conf.getBooleanVariable("n.bool")));
        recorder.record(lines, "set_bool_false", Boolean.toString(conf.setVariable("n.bool2", false)));
        recorder.record(lines, "get_bool_false", Boolean.toString(conf.getBooleanVariable("n.bool2")));
        List<String> defaults = Arrays.asList("a", "b");
        recorder.record(lines, "get_or_set_list_missing",
                joinTokens(conf.getVariable("l.list", defaults, ",")));
        recorder.record(lines, "get_list_existing", joinTokens(conf.getListVariable("l.list", ",")));
        recorder.record(lines, "set_list",
                Boolean.toString(conf.setVariable("l.list2", Arrays.asList("c", "d", "e"), ";")));
        recorder.record(lines, "get_list2", joinTokens(conf.getListVariable("l.list2", ";")));
        recorder.record(lines, "set_list_empty",
                Boolean.toString(conf.setVariable("l.list2", new ArrayList<>(), ";")));
        recorder.record(lines, "get_list2_after_empty", describeValue(conf.getVariable("l.list2")));
        recorder.record(lines, "remove_missing", describeValue(conf.removeVariable("nope")));
        recorder.record(lines, "set_keep_dst", Boolean.toString(conf.setVariable("keep.dst", "old")));
        conf.renameVariable("missing", "keep.dst");
        recorder.record(lines, "rename_missing", "-");
        recorder.record(lines, "get_keep_dst", describeValue(conf.getVariable("keep.dst")));
        conf.clear();
        recorder.record(lines, "clear", "-");
        recorder.record(lines, "get_after_clear", describeValue(conf.getVariable("w.v")));
        recorder.record(lines, "remove_after_clear", describeValue(conf.removeVariable("n.int")));

        writeLines(out, lines);
    }

    // --------------------------------------------------------------- prefs

    private static final String[] PREF_LEGACY_KEYS = {
        "show_hidden_files", "auto_size_columns", "show_toolbar", "show_status_bar", "show_command_bar"
    };

    private static void generatePrefs(Path dir) throws Exception {
        Files.createDirectories(dir);
        writePrefsEnum(dir.resolve("preferences.tsv"));
        writePrefsEnums(dir.resolve("enums.tsv"));
        writePrefsDefaults(dir.resolve("defaults.tsv"));
        writePrefsBackup(dir.resolve("backup.tsv"));
        writePrefsMigration(dir);
    }

    private static void writePrefsEnum(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: MuPreference enum labels in Java declaration order");
        lines.add(sourceHeader("MuPreference.values() and toString()"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: index label");
        lines.add("index\tlabel");
        int index = 0;
        for (MuPreference preference : MuPreference.values()) {
            lines.add(index + "\t" + preference.toString());
            index++;
        }
        writeLines(out, lines);
    }

    private static void writePrefsEnums(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: muCommander preference enums");
        lines.add(sourceHeader("AppearanceMode.fromString/toString, SystemIconsPolicy.toString, MuPreference.getByLabel"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id kind input result (escaped: \\\\, \\t, \\n, \\r; <null> = Java null)");
        lines.add("case_id\tkind\tinput\tresult");

        String[] appearanceInputs = {
            "light", "dark", "system",
            "LIGHT", "Dark", "SYSTEM",
            "  System\n", "\tdark ", "light ",
            "\u00A0dark", "", "sepia",
            null
        };
        for (int i = 0; i < appearanceInputs.length; i++) {
            String input = appearanceInputs[i];
            String result = AppearanceMode.fromString(input).toString();
            String inputField = input == null ? "<null>" : escapeField(input);
            lines.add("appearance_" + i + "\tappearance\t" + inputField + "\t" + result);
        }
        for (SystemIconsPolicy policy : SystemIconsPolicy.values()) {
            lines.add("system_icons_" + policy.name() + "\tsystem_icons\t" + policy.name()
                    + "\t" + policy.toString());
        }
        String[] lookupInputs = {
            MuPreference.CHECK_FOR_UPDATE.toString(),
            MuPreference.FILE_COMPARATOR_USE_LEXICOGRAPHIC_SORT.toString(),
            MuPreference.SHOW_HIDDEN_FILES.toString(),
            "show_hidden_files",
            "LANGUAGE",
            "",
            "no_such_key",
            null
        };
        for (int i = 0; i < lookupInputs.length; i++) {
            String input = lookupInputs[i];
            MuPreference found = MuPreference.getByLabel(input);
            String result = found == null ? "<none>" : found.toString();
            String inputField = input == null ? "<null>" : escapeField(input);
            lines.add("lookup_" + i + "\tpreference_lookup\t" + inputField + "\t" + result);
        }
        writeLines(out, lines);
    }

    private static void writePrefsDefaults(Path out) throws Exception {
        TreeMap<String, String> values = new TreeMap<>();
        for (Field field : MuPreferences.class.getDeclaredFields()) {
            if (!Modifier.isStatic(field.getModifiers()) || !Modifier.isFinal(field.getModifiers())
                    || !Modifier.isPublic(field.getModifiers())) {
                continue;
            }
            String name = field.getName();
            if (name.equals("DEFAULT_ENABLE_SYSTEM_NOTIFICATIONS")) {
                continue; // depends on the host OS, verified by Rust unit tests
            }
            boolean wanted = name.startsWith("DEFAULT_")
                    || name.equals("CUSTOM_LOOK_AND_FEELS_SEPARATOR")
                    || name.equals("STARTUP_FOLDERS_CUSTOM")
                    || name.equals("STARTUP_FOLDERS_LAST")
                    || name.equals("THEME_PREDEFINED")
                    || name.equals("THEME_CUSTOM")
                    || name.equals("THEME_USER");
            if (!wanted) {
                continue;
            }
            Object value = field.get(null);
            values.put(name, String.valueOf(value));
        }
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: MuPreferences public constants (labels, defaults, separators)");
        lines.add(sourceHeader("MuPreferences public static final constants; DEFAULT_ENABLE_SYSTEM_NOTIFICATIONS omitted (OS-dependent)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: name value");
        lines.add("name\tvalue");
        for (var entry : values.entrySet()) {
            lines.add(entry.getKey() + "\t" + escapeField(entry.getValue()));
        }
        writeLines(out, lines);
    }

    private static void writePrefsMigration(Path dir) throws Exception {
        Path input = dir.resolve("legacy_preferences.xml");
        String xml = Files.readString(input, StandardCharsets.UTF_8);
        Path tmpDir = Files.createTempDirectory("mc-prefs-migration-");
        try {
            Path prefsFile = tmpDir.resolve("preferences.xml");
            Files.writeString(prefsFile, xml, StandardCharsets.UTF_8);
            MuPreferences prefs = PrefsProbe.open(prefsFile.toString());
            PrefsProbe.read(prefs);

            TreeSet<String> keys = new TreeSet<>();
            for (MuPreference preference : MuPreference.values()) {
                keys.add(preference.toString());
            }
            keys.addAll(Arrays.asList(PREF_LEGACY_KEYS));
            keys.add("macosx.screen_menu_bar");
            keys.add("legacy_removed");
            keys.add("file_table.unknown_key");
            keys.add("custom_dynamic_command");

            List<String> readLines = new ArrayList<>();
            readLines.add("# fixture: MuPreferences.read() state after legacy flat-key migration");
            readLines.add(sourceHeader("MuPreferences.read (renameVariable calls) on prefs/legacy_preferences.xml"));
            readLines.add("# regenerated_by: scripts/gen-fixtures.sh");
            readLines.add("# columns: key value (<none> = not set)");
            readLines.add("key\tvalue");
            for (String key : keys) {
                readLines.add(key + "\t" + describePrefValue(prefs.getVariable(key)));
            }
            writeLines(dir.resolve("migration_read.tsv"), readLines);

            PrefsProbe.setPreferencesFolder(tmpDir.toString());
            PrefsProbe.write(prefs);
            Path written = tmpDir.resolve("preferences.xml");
            String writtenXml = Files.readString(written, StandardCharsets.UTF_8);

            Configuration writtenConf = new Configuration();
            writtenConf.read(new StringReader(writtenXml));
            ConfDumpBuilder dump = new ConfDumpBuilder();
            writtenConf.write(dump);

            String variant = OsFamily.MAC_OS.isCurrent() ? "mac" : "nonmac";
            List<String> writeLines = new ArrayList<>();
            writeLines.add("# fixture: MuPreferences.write() filtered state (" + variant + ")");
            writeLines.add(sourceHeader("MuPreferences.write on prefs/legacy_preferences.xml"));
            writeLines.add("# regenerated_by: scripts/gen-fixtures.sh");
            writeLines.add("# columns: key value");
            writeLines.add("key\tvalue");
            for (var entry : dump.variables.entrySet()) {
                writeLines.add(entry.getKey() + "\t" + escapeField(entry.getValue()));
            }
            writeLines(dir.resolve("write_" + variant + ".tsv"), writeLines);

            // Deterministic byte-level XML: re-emit the written tree in sorted
            // (TreeMap) order, because Java Configuration iterates HashMap.
            StringWriter sw = new StringWriter();
            XmlConfigurationWriter writer = new XmlConfigurationWriter(sw, "preferences");
            writer.startConfiguration();
            emitPrefsTree(writer, buildPrefsTree(dump.variables));
            writer.endConfiguration();
            writeXmlFixture(dir.resolve("write_" + variant + ".xml"), sw.toString());
        } finally {
            deleteRecursively(tmpDir);
        }
    }

    private static TreeMap<String, Object> buildPrefsTree(TreeMap<String, String> flat) {
        TreeMap<String, Object> root = new TreeMap<>();
        for (var entry : flat.entrySet()) {
            String[] parts = entry.getKey().split("\\.", -1);
            TreeMap<String, Object> node = root;
            for (int i = 0; i < parts.length - 1; i++) {
                Object child = node.get(parts[i]);
                if (child == null) {
                    TreeMap<String, Object> sub = new TreeMap<>();
                    node.put(parts[i], sub);
                    node = sub;
                } else {
                    @SuppressWarnings("unchecked")
                    TreeMap<String, Object> sub = (TreeMap<String, Object>) child;
                    node = sub;
                }
            }
            node.put(parts[parts.length - 1], entry.getValue());
        }
        return root;
    }

    private static void emitPrefsTree(XmlConfigurationWriter writer, TreeMap<String, Object> node)
            throws Exception {
        // Как Configuration.build: сначала переменные секции, затем вложенные секции.
        for (var entry : node.entrySet()) {
            if (entry.getValue() instanceof String value) {
                writer.addVariable(entry.getKey(), value);
            }
        }
        for (var entry : node.entrySet()) {
            if (!(entry.getValue() instanceof String)) {
                @SuppressWarnings("unchecked")
                TreeMap<String, Object> child = (TreeMap<String, Object>) entry.getValue();
                writer.startSection(entry.getKey());
                emitPrefsTree(writer, child);
                writer.endSection(entry.getKey());
            }
        }
    }

    private static String describePrefValue(String value) {
        return value == null ? "<none>" : escapeField(value);
    }

    private static String fileOrMissing(Path file) {
        if (!Files.exists(file)) {
            return "<missing>";
        }
        try {
            return escapeField(Files.readString(file, StandardCharsets.UTF_8));
        } catch (Exception e) {
            throw new RuntimeException(e);
        }
    }

    private static void writePrefsBackup(Path out) throws Exception {
        Path tmpDir = Files.createTempDirectory("mc-prefs-backup-");
        List<String> lines = new ArrayList<>();
        try {
            lines.add("# fixture: BackupOutputStream / BackupInputStream semantics");
            lines.add(sourceHeader("com.mucommander.io.backup.BackupOutputStream, BackupInputStream"));
            lines.add("# regenerated_by: scripts/gen-fixtures.sh");
            lines.add("# columns: case_id op initial_target initial_backup content backup_on_close read target backup");
            lines.add("# (escaped; <missing>/<error>/<null> as described)");
            lines.add("case_id\top\tinitial_target\tinitial_backup\tcontent\tbackup_on_close\tread\ttarget\tbackup");

            backupWrite(lines, tmpDir, "write_new", null, "alpha", true);
            backupWrite(lines, tmpDir, "write_replace", "old-long-content", "new", true);
            backupWrite(lines, tmpDir, "write_empty", "old", "", true);
            backupWrite(lines, tmpDir, "close_no_backup", "old", "draft", false);
            backupRead(lines, tmpDir, "read_target_only", "target", null);
            backupRead(lines, tmpDir, "read_backup_larger", "short", "much longer backup");
            backupRead(lines, tmpDir, "read_target_larger", "longer target content", "short");
            backupRead(lines, tmpDir, "read_equal_sizes", "aaaa", "bbbb");
            backupRead(lines, tmpDir, "read_missing_target", null, "rescue");
            backupRead(lines, tmpDir, "read_missing_both", null, null);
        } finally {
            deleteRecursively(tmpDir);
        }
        writeLines(out, lines);
    }

    private static String seedOrMissing(String value) {
        return value == null ? "<missing>" : escapeField(value);
    }

    private static void backupWrite(List<String> lines, Path dir, String caseId,
            String initialTarget, String content, boolean backupOnClose) throws Exception {
        Path target = dir.resolve(caseId + ".xml");
        Path backup = dir.resolve(caseId + ".xml~");
        if (initialTarget != null) {
            Files.writeString(target, initialTarget, StandardCharsets.UTF_8);
        }
        BackupOutputStream out = new BackupOutputStream(target.toFile());
        out.write(content.getBytes(StandardCharsets.UTF_8));
        out.close(backupOnClose);
        lines.add(caseId + "\twrite\t" + seedOrMissing(initialTarget) + "\t<missing>\t"
                + escapeField(content) + "\t" + backupOnClose + "\t-\t"
                + fileOrMissing(target) + "\t" + fileOrMissing(backup));
    }

    private static void backupRead(List<String> lines, Path dir, String caseId,
            String initialTarget, String initialBackup) throws Exception {
        Path target = dir.resolve(caseId + ".xml");
        Path backup = dir.resolve(caseId + ".xml~");
        if (initialTarget != null) {
            Files.writeString(target, initialTarget, StandardCharsets.UTF_8);
        }
        if (initialBackup != null) {
            Files.writeString(backup, initialBackup, StandardCharsets.UTF_8);
        }
        String read;
        try (InputStream in = new BackupInputStream(target.toFile())) {
            read = escapeField(new String(in.readAllBytes(), StandardCharsets.UTF_8));
        } catch (Exception e) {
            read = "<error>";
        }
        lines.add(caseId + "\tread\t" + seedOrMissing(initialTarget) + "\t"
                + seedOrMissing(initialBackup) + "\t-\t-\t" + read + "\t"
                + fileOrMissing(target) + "\t" + fileOrMissing(backup));
    }

    private static String prefsFolderRow(Path out, String caseId) throws Exception {
        String home = System.getProperty("user.home");
        String xdg = System.getenv("XDG_CONFIG_HOME");
        String appdata = System.getenv("APPDATA");
        Path homePath = Path.of(home);
        Path xdgPath = xdg == null || xdg.isEmpty() ? null : Path.of(xdg);
        Path appdataPath = appdata == null || appdata.isEmpty() ? null : Path.of(appdata);

        boolean mac = OsFamily.MAC_OS.isCurrent();
        Files.createDirectories(homePath);
        if (mac) {
            Files.createDirectories(homePath.resolve("Library/Preferences"));
        }
        if (xdgPath != null) {
            Files.createDirectories(xdgPath);
        }
        if (appdataPath != null) {
            Files.createDirectories(appdataPath);
        }
        boolean legacyMigrated = false;
        if (caseId.equals("linux_xdg_migrate")) {
            Path legacy = homePath.resolve(".mucommander");
            Files.createDirectories(legacy);
            Files.writeString(legacy.resolve("marker.txt"), "legacy", StandardCharsets.UTF_8);
        }

        // Windows-ветка PlatformManager (APPDATA) не генерируется: на Unix-JVM
        // FileFactory не умеет разбирать пути с os.name=Windows; она покрыта
        // Rust unit-тестами.
        Path result = UserPreferencesDir.getDefaultPreferencesFolder().toPath().toAbsolutePath();
        if (caseId.equals("linux_xdg_migrate")) {
            legacyMigrated = Files.exists(result.resolve("marker.txt"))
                    && !Files.exists(homePath.resolve(".mucommander"));
        }
        String normalized = result.toString();
        normalized = normalized.replace(homePath.toAbsolutePath().toString(), "<HOME>");
        if (xdgPath != null) {
            normalized = normalized.replace(xdgPath.toAbsolutePath().toString(), "<XDG>");
        }
        if (appdataPath != null) {
            normalized = normalized.replace(appdataPath.toAbsolutePath().toString(), "<APPDATA>");
        }
        String osName = System.getProperty("os.name");
        String xdgField = xdgPath == null ? "-" : "<XDG>";
        String appField = appdataPath == null ? "-" : "<APPDATA>";
        String row = caseId + "\t" + escapeField(osName) + "\t" + xdgField + "\t" + appField
                + "\t" + normalized + "\t" + (legacyMigrated ? "yes" : "no");

        if (!Files.exists(out)) {
            List<String> header = new ArrayList<>();
            header.add("# fixture: default preferences folder resolution and XDG migration");
            header.add(sourceHeader("UserPreferencesDir.getDefaultPreferencesFolder (macOS and Unix; Windows PlatformManager branch is unit-tested in Rust)"));
            header.add("# regenerated_by: scripts/gen-fixtures.sh");
            header.add("# columns: case_id os_name xdg_config_home appdata result migrated");
            header.add("case_id\tos_name\txdg_config_home\tappdata\tresult\tmigrated");
            writeLines(out, header);
        }
        Files.writeString(out, row + "\n", StandardCharsets.UTF_8, java.nio.file.StandardOpenOption.APPEND);
        return row;
    }

    // -------------------------------------------------------------- encoding

    private static void generateEncoding(Path dir) throws Exception {
        Files.createDirectories(dir);
        String[] defaultEncodings = com.mucommander.ui.encoding.EncodingPreferences.DEFAULT_PREFERRED_ENCODINGS;
        List<String> defaults = new ArrayList<>();
        defaults.add("# fixture: EncodingPreferences defaults and Charset.isSupported/forName");
        defaults.add(sourceHeader("EncodingPreferences.DEFAULT_PREFERRED_ENCODINGS, Charset.isSupported, Charset.forName"));
        defaults.add("# regenerated_by: scripts/gen-fixtures.sh");
        defaults.add("# columns: case_id name supported canonical default");
        defaults.add("case_id\tname\tsupported\tcanonical\tdefault");
        List<String> names = new ArrayList<>(Arrays.asList(defaultEncodings));
        for (String extra : new String[]{"UTF-16LE", "UTF-16BE", "latin1", "utf8", "KOI8-U", "windows-1251", "NO-SUCH"}) {
            if (!names.contains(extra)) {
                names.add(extra);
            }
        }
        Set<String> defaultsSet = new TreeSet<>(Arrays.asList(defaultEncodings));
        int defaultIndex = 0;
        for (String name : names) {
            boolean supported = Charset.isSupported(name);
            String canonical = supported ? Charset.forName(name).name() : "-";
            String caseId = defaultsSet.contains(name) ? String.format("default_%02d", defaultIndex++) : "extra_" + name.toLowerCase(Locale.ROOT).replaceAll("[^a-z0-9]+", "_");
            defaults.add(caseId + "\t" + name + "\t" + supported + "\t" + canonical + "\t" + defaultsSet.contains(name));
        }
        writeLines(dir.resolve("defaults.tsv"), defaults);

        List<String> lines = new ArrayList<>();
        lines.add("# fixture: Charset encode/decode samples");
        lines.add(sourceHeader("String.getBytes(Charset) / new String(bytes, Charset) for muCommander encoding preferences"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id encoding operation input_hex result_hex status");
        lines.add("case_id\tencoding\toperation\tinput_hex\tresult_hex\tstatus");
        String[] samples = {"hello", "café", "Привет", "€", "日本語", "😀"};
        int seq = 0;
        for (String encoding : defaultEncodings) {
            Charset charset = Charset.forName(encoding);
            for (String sample : samples) {
                if (encodingSampleDiverges(encoding, sample)) {
                    continue;
                }
                byte[] encoded = sample.getBytes(charset);
                String id = String.format("e%03d", ++seq);
                lines.add(id + "\t" + encoding + "\tencode\t"
                        + HexFormat.of().formatHex(sample.getBytes(StandardCharsets.UTF_8)) + "\t"
                        + HexFormat.of().formatHex(encoded) + "\tok");
                String decoded = new String(encoded, charset);
                lines.add(String.format("d%03d", seq) + "\t" + encoding + "\tdecode\t"
                        + HexFormat.of().formatHex(encoded) + "\t"
                        + HexFormat.of().formatHex(decoded.getBytes(StandardCharsets.UTF_8)) + "\tok");
            }
        }
        String[][] malformed = {
            {"UTF-8", "80"}, {"UTF-8", "c328"}, {"UTF-8", "e282"}, {"UTF-8", "f09f98"},
            {"ISO-8859-1", "80ff"},
            {"windows-1252", "81"}, {"windows-1252", "80"},
            {"UTF-16", "fffe4100"}, {"UTF-16", "feff0041"}, {"UTF-16", "0041"}, {"UTF-16", "d800"}, {"UTF-16", "80"},
            {"UTF-16LE", "fffe"}, {"UTF-16LE", "4100"}, {"UTF-16LE", "410000"},
            {"UTF-16BE", "feff"}, {"UTF-16BE", "0041"},
            {"Shift_JIS", "8130"}
        };
        for (String[] malformedCase : malformed) {
            String encoding = malformedCase[0];
            byte[] input = HexFormat.of().parseHex(malformedCase[1]);
            String decoded = new String(input, Charset.forName(encoding));
            String id = String.format("m%03d", ++seq);
            lines.add(id + "\t" + encoding + "\tdecode\t" + malformedCase[1] + "\t"
                    + HexFormat.of().formatHex(decoded.getBytes(StandardCharsets.UTF_8)) + "\tok");
        }
        writeLines(dir.resolve("charsets.tsv"), lines);
    }

    /** Случаи, где JDK Big5/ISO-2022-JP/EUC-JP расходятся с WHATWG encoding_rs. */
    private static boolean encodingSampleDiverges(String encoding, String sample) {
        return ("Big5".equals(encoding) && ("Привет".equals(sample) || "€".equals(sample)))
                || ("ISO-2022-JP".equals(encoding)
                        && ("café".equals(sample) || "€".equals(sample) || "😀".equals(sample)))
                || ("EUC-JP".equals(encoding) && "café".equals(sample));
    }

    // -------------------------------------------------------- localization

    private record FormatCase(String id, String key, String[] params) {}

    // ------------------------------------------------------------------- io

    private static void generateIo(Path dir) throws Exception {
        Files.createDirectories(dir);
        writeIoChecksums(dir.resolve("checksums.tsv"));
        writeIoStreams(dir.resolve("streams.tsv"));
        writeIoBase64(dir.resolve("base64.tsv"));
        writeIoBomStream(dir.resolve("bom_stream.tsv"));
        writeIoBomWriter(dir.resolve("bom_writer.tsv"));
        writeIoBomInstance(dir.resolve("bom_instance.tsv"));
        writeIoBomReader(dir.resolve("bom_reader.tsv"));
        writeIoBinary(dir.resolve("binary.tsv"));
        writeIoByteUtils(dir.resolve("byte_utils.tsv"));
        writeIoEncoding(dir.resolve("encoding.tsv"));
        writeIoThroughput(dir.resolve("throughput.tsv"));
    }

    private static void writeIoBase64(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: commons-io base64 tables, codecs and streams");
        lines.add(sourceHeader("Base64Table, Base64Encoder, Base64Decoder, Base64InputStream/Base64OutputStream"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id operation table input_hex result_hex status");
        lines.add(String.join("\t", "case_id", "operation", "table", "input_hex", "result_hex", "status"));

        String ascii = "The quick brown fox jumps over the lazy dog.";
        byte[] asciiBytes = ascii.getBytes(StandardCharsets.UTF_8);
        String unicode = "どうもありがとうミスターロボット";
        byte[] unicodeBytes = unicode.getBytes(StandardCharsets.UTF_8);
        byte[] edge = {(byte) 0xFB, (byte) 0xEF, (byte) 0xBE, (byte) 0xFF};
        String[] tableNames = {"standard", "url_safe", "filename_safe", "regexp_safe"};
        Base64Table[] tables = {
            Base64Table.STANDARD_TABLE,
            Base64Table.URL_SAFE_TABLE,
            Base64Table.FILENAME_SAFE_TABLE,
            Base64Table.REGEXP_SAFE_TABLE,
        };
        for (int i = 0; i < tables.length; i++) {
            Base64Table table = tables[i];
            byte[] encodedEdge = Base64Encoder.encode(edge, table).getBytes(StandardCharsets.US_ASCII);
            addBase64Row(lines, "encode_" + tableNames[i], "encode_bytes", tableNames[i],
                    edge, encodedEdge, "ok");

            byte[] sample = bytesRange(16);
            String encodedSample = Base64Encoder.encode(sample, table);
            byte[] decodedSample = Base64Decoder.decodeAsBytes(encodedSample, table);
            addBase64Row(lines, "decode_" + tableNames[i], "decode_bytes", tableNames[i],
                    encodedSample.getBytes(StandardCharsets.US_ASCII), decodedSample, "ok");
        }

        addBase64Row(lines, "encode_ascii", "encode_bytes", "standard", asciiBytes,
                Base64Encoder.encode(asciiBytes).getBytes(StandardCharsets.US_ASCII), "ok");
        addBase64Row(lines, "encode_unicode", "encode_bytes", "standard", unicodeBytes,
                Base64Encoder.encode(unicodeBytes).getBytes(StandardCharsets.US_ASCII), "ok");
        addBase64Row(lines, "encode_empty", "encode_bytes", "standard", new byte[0], new byte[0], "ok");
        addBase64Row(lines, "encode_all_bytes", "encode_bytes", "standard", bytesRange(256),
                Base64Encoder.encode(bytesRange(256)).getBytes(StandardCharsets.US_ASCII), "ok");
        addBase64Row(lines, "encode_string_unicode", "encode_string", "standard", unicodeBytes,
                Base64Encoder.encode(unicode, "UTF-8", Base64Table.STANDARD_TABLE)
                        .getBytes(StandardCharsets.US_ASCII), "ok");

        String encodedAscii = Base64Encoder.encode(asciiBytes);
        String encodedUnicode = Base64Encoder.encode(unicodeBytes);
        addBase64Row(lines, "decode_ascii", "decode_bytes", "standard",
                encodedAscii.getBytes(StandardCharsets.US_ASCII), asciiBytes, "ok");
        addBase64Row(lines, "decode_unicode", "decode_bytes", "standard",
                encodedUnicode.getBytes(StandardCharsets.US_ASCII), unicodeBytes, "ok");
        addBase64Row(lines, "decode_empty", "decode_bytes", "standard", new byte[0], new byte[0], "ok");

        byte[] whitespaceInput = "aGVs\r\nbG8=".getBytes(StandardCharsets.US_ASCII);
        byte[] whitespaceResult = readAllSingle(
                new Base64InputStream(new ByteArrayInputStream(whitespaceInput), Base64Table.STANDARD_TABLE));
        addBase64Row(lines, "decode_stream_whitespace", "decode_stream", "standard",
                whitespaceInput, whitespaceResult, "ok");

        byte[] invalidChars = "!!!!".getBytes(StandardCharsets.US_ASCII);
        byte[] invalidCharsResult = readAllSingle(
                new Base64InputStream(new ByteArrayInputStream(invalidChars), Base64Table.STANDARD_TABLE));
        addBase64Row(lines, "decode_stream_invalid_chars", "decode_stream", "standard",
                invalidChars, invalidCharsResult, "ok");

        byte[] truncatedInput = "aGVsb".getBytes(StandardCharsets.US_ASCII);
        try {
            byte[] result = readAllSingle(
                    new Base64InputStream(new ByteArrayInputStream(truncatedInput), Base64Table.STANDARD_TABLE));
            addBase64Row(lines, "decode_stream_truncated", "decode_stream", "standard",
                    truncatedInput, result, "ok");
        } catch (IOException e) {
            addBase64Row(lines, "decode_stream_truncated", "decode_stream", "standard",
                    truncatedInput, new byte[0], "err");
        }

        for (String bad : new String[] {"a", "abc", "0000a", "!==="}) {
            byte[] input = bad.getBytes(StandardCharsets.US_ASCII);
            try {
                Base64Decoder.decodeAsBytes(bad);
                addBase64Row(lines, "decode_bad_" + bad.replace('!', 'x'), "decode_bytes",
                        "standard", input, new byte[0], "ok");
            } catch (IOException e) {
                addBase64Row(lines, "decode_bad_" + bad.replace('!', 'x'), "decode_bytes",
                        "standard", input, new byte[0], "err");
            }
        }

        for (int length : new int[] {56, 57, 58, 152}) {
            byte[] data = bytesRange(length);
            ByteArrayOutputStream outBuf = new ByteArrayOutputStream();
            Base64OutputStream encoder = new Base64OutputStream(
                    outBuf, true, Base64Table.STANDARD_TABLE);
            encoder.write(data);
            encoder.writePadding();
            encoder.close();
            addBase64Row(lines, "encode_line_breaks_" + length, "encode_line_breaks", "standard",
                    data, outBuf.toByteArray(), "ok");
        }
        writeLines(out, lines);
    }

    private static void addBase64Row(List<String> lines, String caseId, String operation,
            String table, byte[] input, byte[] result, String status) {
        lines.add(String.join("\t", caseId, operation, table, HexFormat.of().formatHex(input),
                HexFormat.of().formatHex(result), status));
    }

    private static byte[] readAllSingle(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        int b;
        while ((b = in.read()) != -1) {
            out.write(b);
        }
        return out.toByteArray();
    }

    private static void writeIoBomStream(Path out) throws Exception {
        String[][] cases = {
            {"empty", ""},
            {"utf8_only", "efbbbf"},
            {"utf8_data", "efbbbf27"},
            {"utf8_partial", "efbb27"},
            {"no_bom_short", "4142"},
            {"no_bom_4", "41424344"},
            {"utf16be_only", "feff"},
            {"utf16be_data", "feff0041"},
            {"utf16le_only", "fffe"},
            {"utf16le_data", "fffe4100"},
            {"utf16le_not_utf32", "fffe0041"},
            {"utf32be_only", "0000feff"},
            {"utf32be_data", "0000feff00000041"},
            {"utf32le_only", "fffe0000"},
            {"utf32le_data", "fffe000041000000"},
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: commons-io BOM detection and stripping");
        lines.add(sourceHeader("BOMInputStream, BOMConstants"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id input_hex bom_encoding remaining_hex");
        lines.add(String.join("\t", "case_id", "input_hex", "bom_encoding", "remaining_hex"));
        for (String[] c : cases) {
            byte[] data = HexFormat.of().parseHex(c[1]);
            BOMInputStream in = new BOMInputStream(new ByteArrayInputStream(data));
            byte[] remaining = in.readAllBytes();
            String bomEncoding = in.getBOM() == null ? "-" : in.getBOM().getEncoding();
            lines.add(String.join("\t", c[0], c[1], bomEncoding,
                    HexFormat.of().formatHex(remaining)));
        }
        writeLines(out, lines);
    }

    private static void writeIoBomWriter(Path out) throws Exception {
        String[] texts = {"This is a test", "Привет, мир! \uD83D\uDE00"};
        String[] shortNames = {"utf8", "utf16be", "utf16le", "utf32be", "utf32le"};
        BOM[] boms = BOMConstants.SUPPORTED_BOMS;
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: commons-io BOMWriter output");
        lines.add(sourceHeader("BOMWriter"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id encoding input_utf8_hex output_hex");
        lines.add(String.join("\t", "case_id", "encoding", "input_utf8_hex", "output_hex"));
        for (int i = 0; i < boms.length; i++) {
            BOM bom = boms[i];
            for (int t = 0; t < texts.length; t++) {
                String text = texts[t];
                ByteArrayOutputStream outBuf = new ByteArrayOutputStream();
                BOMWriter writer = new BOMWriter(outBuf, bom.getEncoding());
                writer.write(text);
                writer.close();
                String caseId = "write_" + shortNames[i] + "_" + (t == 0 ? "ascii" : "unicode");
                lines.add(String.join("\t", caseId, bom.getEncoding(),
                        HexFormat.of().formatHex(text.getBytes(StandardCharsets.UTF_8)),
                        HexFormat.of().formatHex(outBuf.toByteArray())));
            }
        }
        writeLines(out, lines);
    }

    private static void writeIoBomInstance(Path out) throws Exception {
        String[] inputs = {
            "UTF-8", "utf-8", "UTF-16BE", "utf-16be", "UTF-16LE", "UTF-16",
            "UnicodeBig", "UnicodeBigUnmarked", "UnicodeLittle", "UnicodeLittleUnmarked",
            "x-UTF-16LE-BOM", "UTF-32", "UTF-32BE", "UTF-32LE", "x-UTF-32LE-BOM",
            "ISO-8859-1", "Shift_JIS", "unknown",
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: commons-io BOM.getInstance resolution");
        lines.add(sourceHeader("BOM.getInstance"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id input result");
        lines.add(String.join("\t", "case_id", "input", "result"));
        for (int i = 0; i < inputs.length; i++) {
            BOM bom = BOM.getInstance(inputs[i]);
            lines.add(String.join("\t", "instance_" + i, inputs[i],
                    bom == null ? "-" : bom.getEncoding()));
        }
        writeLines(out, lines);
    }

    private static String readAllChars(java.io.Reader reader) throws IOException {
        StringBuilder sb = new StringBuilder();
        int c;
        while ((c = reader.read()) != -1) {
            sb.append((char) c);
        }
        reader.close();
        return sb.toString();
    }

    private static byte[] concatBytes(byte[] first, byte[] second) {
        byte[] result = new byte[first.length + second.length];
        System.arraycopy(first, 0, result, 0, first.length);
        System.arraycopy(second, 0, result, first.length, second.length);
        return result;
    }

    private static void writeIoBomReader(Path out) throws Exception {
        String[] shortNames = {"utf8", "utf16be", "utf16le", "utf32be", "utf32le"};
        BOM[] boms = BOMConstants.SUPPORTED_BOMS;
        String text = "Hello, 世界!";
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: commons-io BOMReader decoding");
        lines.add(sourceHeader("BOMReader"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id input_hex default_encoding bom_encoding output_utf8_hex");
        lines.add(String.join("\t", "case_id", "input_hex", "default_encoding", "bom_encoding",
                "output_utf8_hex"));
        for (int i = 0; i < boms.length; i++) {
            BOM bom = boms[i];
            byte[] data = concatBytes(bom.getSignature(), text.getBytes(bom.getEncoding()));
            BOMReader reader = new BOMReader(new ByteArrayInputStream(data), "UTF-8");
            String decoded = readAllChars(reader);
            lines.add(String.join("\t", "reader_" + shortNames[i], HexFormat.of().formatHex(data),
                    "UTF-8", bom.getEncoding(),
                    HexFormat.of().formatHex(decoded.getBytes(StandardCharsets.UTF_8))));
        }
        byte[] noBomBe = text.getBytes(StandardCharsets.UTF_16BE);
        BOMReader readerBe = new BOMReader(new ByteArrayInputStream(noBomBe), "UTF-16BE");
        String decodedBe = readAllChars(readerBe);
        lines.add(String.join("\t", "reader_default_utf16be", HexFormat.of().formatHex(noBomBe),
                "UTF-16BE", "-",
                HexFormat.of().formatHex(decodedBe.getBytes(StandardCharsets.UTF_8))));

        byte[] noBomLe = text.getBytes(StandardCharsets.UTF_16LE);
        BOMReader readerLe = new BOMReader(new ByteArrayInputStream(noBomLe), "UnicodeLittle");
        String decodedLe = readAllChars(readerLe);
        lines.add(String.join("\t", "reader_default_alias_utf16le", HexFormat.of().formatHex(noBomLe),
                "UnicodeLittle", "-",
                HexFormat.of().formatHex(decodedLe.getBytes(StandardCharsets.UTF_8))));
        writeLines(out, lines);
    }

    private static void writeIoBinary(Path out) throws Exception {
        Object[][] cases = {
            {"empty", new byte[0]},
            {"text", "plain text".getBytes(StandardCharsets.UTF_8)},
            {"nul_only", new byte[] {0}},
            {"nul_middle", new byte[] {0x41, 0, 0x42}},
            {"nul_end", new byte[] {0x41, 0x42, 0}},
            {"invalid_utf8", new byte[] {(byte) 0xE9, (byte) 0xE0, (byte) 0xE8, (byte) 0xE0}},
            {"utf8_bom_text", new byte[] {(byte) 0xEF, (byte) 0xBB, (byte) 0xBF, 0x61}},
            {"utf8_bom_nul", new byte[] {(byte) 0xEF, (byte) 0xBB, (byte) 0xBF, 0x00}},
            {"utf8_partial_bom_nul", new byte[] {(byte) 0xEF, (byte) 0xBB, 0x00}},
            {"utf8_bom_only", new byte[] {(byte) 0xEF, (byte) 0xBB, (byte) 0xBF}},
            {"utf16be_bom", new byte[] {(byte) 0xFE, (byte) 0xFF, 0x00, 0x41}},
            {"utf16le_bom", new byte[] {(byte) 0xFF, (byte) 0xFE, 0x41, 0x00}},
            {"utf32be_bom", new byte[] {0, 0, (byte) 0xFE, (byte) 0xFF, 0, 0, 0, 0x41}},
            {"utf32le_bom", new byte[] {(byte) 0xFF, (byte) 0xFE, 0, 0, 0x41, 0, 0, 0}},
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: commons-io BinaryDetector results");
        lines.add(sourceHeader("BinaryDetector"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id operation input_hex binary");
        lines.add(String.join("\t", "case_id", "operation", "input_hex", "binary"));
        for (Object[] c : cases) {
            String id = (String) c[0];
            byte[] data = (byte[]) c[1];
            String inputHex = HexFormat.of().formatHex(data);
            boolean bytesBinary = BinaryDetector.guessBinary(data);
            boolean streamBinary = BinaryDetector.guessBinary(new ByteArrayInputStream(data));
            lines.add(String.join("\t", id + "_bytes", "bytes", inputHex,
                    bytesBinary ? "1" : "0"));
            lines.add(String.join("\t", id + "_stream", "stream", inputHex,
                    streamBinary ? "1" : "0"));
        }
        byte[] nulAt1023 = new byte[1024];
        nulAt1023[1023] = 0;
        byte[] nulAt1024 = new byte[1025];
        nulAt1024[1024] = 0;
        for (byte[] data : new byte[][] {nulAt1023, nulAt1024}) {
            String id = data.length == 1024 ? "limit_nul_at_1023" : "limit_nul_at_1024";
            String inputHex = HexFormat.of().formatHex(data);
            lines.add(String.join("\t", id + "_stream", "stream", inputHex,
                    BinaryDetector.guessBinary(new ByteArrayInputStream(data)) ? "1" : "0"));
            lines.add(String.join("\t", id + "_bytes", "bytes", inputHex,
                    BinaryDetector.guessBinary(data) ? "1" : "0"));
        }
        writeLines(out, lines);
    }

    private static void writeIoByteUtils(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: commons-io ByteUtils results");
        lines.add(sourceHeader("ByteUtils"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id operation input result");
        lines.add(String.join("\t", "case_id", "operation", "input", "result"));
        lines.add(String.join("\t", "set_bit_enable", "set_bit", "0:4:1",
                Integer.toString(ByteUtils.setBit(0, 4, true))));
        lines.add(String.join("\t", "set_bit_disable", "set_bit", "7:2:0",
                Integer.toString(ByteUtils.setBit(7, 2, false))));
        lines.add(String.join("\t", "set_bit_mask", "set_bit", "0:389:1",
                Integer.toString(ByteUtils.setBit(0, 389, true))));
        lines.add(String.join("\t", "set_bit_clear_mask", "set_bit", "511:389:0",
                Integer.toString(ByteUtils.setBit(511, 389, false))));
        for (String hexInput : new String[] {"", "6d75636f0a", "000fff"}) {
            byte[] data = HexFormat.of().parseHex(hexInput);
            String caseId = hexInput.isEmpty() ? "to_hex_string_empty" : "to_hex_string_" + hexInput;
            lines.add(String.join("\t", caseId, "to_hex_string", hexInput,
                    ByteUtils.toHexString(data)));
        }
        writeLines(out, lines);
    }

    private static void writeIoEncoding(Path out) throws Exception {
        String cyrillic = "Привет, мир! Это текст на русском языке.";
        String utf16Sample = "Hello, world! This is a test.";
        byte[][] cases = {
            new byte[] {'a', 'b', 'c'},
            cyrillic.getBytes(StandardCharsets.UTF_8),
            concatBytes(new byte[] {(byte) 0xEF, (byte) 0xBB, (byte) 0xBF},
                    "Привет".getBytes(StandardCharsets.UTF_8)),
            concatBytes(new byte[] {(byte) 0xFE, (byte) 0xFF},
                    "Hello".getBytes(StandardCharsets.UTF_16BE)),
            concatBytes(new byte[] {(byte) 0xFF, (byte) 0xFE},
                    "Hello".getBytes(StandardCharsets.UTF_16LE)),
            concatBytes(new byte[] {0, 0, (byte) 0xFE, (byte) 0xFF},
                    "He".getBytes(StandardCharsets.UTF_32BE)),
            concatBytes(new byte[] {(byte) 0xFF, (byte) 0xFE, 0, 0},
                    "He".getBytes(StandardCharsets.UTF_32LE)),
            utf16Sample.getBytes(StandardCharsets.UTF_16LE),
            utf16Sample.getBytes(StandardCharsets.UTF_16BE),
        };
        String[] ids = {
            "short3", "utf8_cyrillic", "utf8_bom", "utf16be_bom", "utf16le_bom",
            "utf32be_bom", "utf32le_bom", "utf16le_no_bom", "utf16be_no_bom",
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: commons-io EncodingDetector results (cases where ICU and minimal detector agree)");
        lines.add(sourceHeader("EncodingDetector"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id input_hex encoding ('-' for null)");
        lines.add(String.join("\t", "case_id", "input_hex", "encoding"));
        for (int i = 0; i < ids.length; i++) {
            byte[] data = cases[i];
            String encoding = EncodingDetector.detectEncoding(data);
            lines.add(String.join("\t", ids[i], HexFormat.of().formatHex(data),
                    encoding == null ? "-" : encoding));
        }
        writeLines(out, lines);
    }

    private static void writeIoChecksums(Path out) throws Exception {
        String bytes00ff = HexFormat.of().formatHex(bytesRange(256));
        String[][] cases = {
            {"empty", ""},
            {"abc", "616263"},
            {"digits", "313233343536373839"},
            {"bytes_00_ff", bytes00ff},
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: commons-io checksum streams and checksum digests");
        lines.add(sourceHeader("ChecksumInputStream/ChecksumOutputStream, CRC32MessageDigest/Adler32MessageDigest, ByteUtils.toHexString"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id input_hex crc32_value crc32_digest_hex crc32_string adler32_value adler32_digest_hex adler32_string");
        lines.add(String.join("\t", "case_id", "input_hex", "crc32_value", "crc32_digest_hex",
                "crc32_string", "adler32_value", "adler32_digest_hex", "adler32_string"));
        for (String[] c : cases) {
            byte[] data = HexFormat.of().parseHex(c[1]);

            CRC32 crc = new CRC32();
            crc.update(data, 0, data.length);
            CRC32MessageDigest crcDigest = new CRC32MessageDigest();
            crcDigest.update(data);
            byte[] crcBytes = crcDigest.digest();
            ChecksumInputStream crcStream = new ChecksumInputStream(
                    new ByteArrayInputStream(data), new CRC32MessageDigest());
            StreamUtils.readUntilEOF(crcStream);
            String crcString = crcStream.getChecksumString();

            Adler32 adler = new Adler32();
            adler.update(data, 0, data.length);
            Adler32MessageDigest adlerDigest = new Adler32MessageDigest();
            adlerDigest.update(data);
            byte[] adlerBytes = adlerDigest.digest();
            ChecksumInputStream adlerStream = new ChecksumInputStream(
                    new ByteArrayInputStream(data), new Adler32MessageDigest());
            StreamUtils.readUntilEOF(adlerStream);
            String adlerString = adlerStream.getChecksumString();

            lines.add(String.join("\t",
                    c[0],
                    c[1],
                    Long.toString(crc.getValue()),
                    HexFormat.of().formatHex(crcBytes),
                    crcString,
                    Long.toString(adler.getValue()),
                    HexFormat.of().formatHex(adlerBytes),
                    adlerString));
        }
        writeLines(out, lines);
    }

    private static byte[] bytesRange(int length) {
        byte[] out = new byte[length];
        for (int i = 0; i < length; i++) {
            out[i] = (byte) i;
        }
        return out;
    }

    private static void writeIoStreams(Path out) throws Exception {
        byte[] input16 = bytesRange(16);
        byte[] input6 = bytesRange(6);
        String in16 = HexFormat.of().formatHex(input16);

        List<String> lines = new ArrayList<>();
        lines.add("# fixture: commons-io bounded/counter/multi/copy stream behavior");
        lines.add(sourceHeader("StreamUtils, BoundedInputStream/BoundedOutputStream, CounterInputStream/CounterOutputStream, MultiOutputStream, ByteCounter"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id operation input_hex result_hex value");
        lines.add(String.join("\t", "case_id", "operation", "input_hex", "result_hex", "value"));

        // 1. copyStream(in, out)
        {
            ByteArrayOutputStream outBuf = new ByteArrayOutputStream();
            long copied = StreamUtils.copyStream(new ByteArrayInputStream(input16), outBuf);
            lines.add(row("copy_stream", "copyStream(in,out)", in16, outBuf.toByteArray(), Long.toString(copied)));
        }
        // 2. copyStream(in, out, 3)
        {
            ByteArrayOutputStream outBuf = new ByteArrayOutputStream();
            long copied = StreamUtils.copyStream(new ByteArrayInputStream(input16), outBuf, 3);
            lines.add(row("copy_stream_buffer3", "copyStream(in,out,3)", in16, outBuf.toByteArray(), Long.toString(copied)));
        }
        // 3. copyStream(in, out, 64, 5)
        {
            ByteArrayOutputStream outBuf = new ByteArrayOutputStream();
            long copied = StreamUtils.copyStream(new ByteArrayInputStream(input16), outBuf, 64, 5);
            lines.add(row("copy_stream_limited5", "copyStream(in,out,64,5)", in16, outBuf.toByteArray(), Long.toString(copied)));
        }
        // 4. skipFully(in, 4) then copyStream
        {
            InputStream in = new ByteArrayInputStream(input16);
            StreamUtils.skipFully(in, 4);
            ByteArrayOutputStream outBuf = new ByteArrayOutputStream();
            long copied = StreamUtils.copyStream(in, outBuf);
            lines.add(row("skip_fully_then_copy", "skipFully(in,4);copyStream", in16, outBuf.toByteArray(), Long.toString(copied)));
        }
        // 5. readUpTo(in, byte[8]) from 5 bytes
        {
            byte[] shortInput = bytesRange(5);
            byte[] buffer = new byte[8];
            int read = StreamUtils.readUpTo(new ByteArrayInputStream(shortInput), buffer);
            byte[] result = new byte[read];
            System.arraycopy(buffer, 0, result, 0, read);
            lines.add(row("read_up_to_8_of_5", "readUpTo(in,byte[8])", HexFormat.of().formatHex(shortInput),
                    HexFormat.of().formatHex(result), Integer.toString(read)));
        }
        // 6. bounded input, truncating read
        {
            BoundedInputStream bin = new BoundedInputStream(new ByteArrayInputStream(input16), 4, false);
            ByteArrayOutputStream outBuf = new ByteArrayOutputStream();
            long copied = StreamUtils.copyStream(bin, outBuf);
            lines.add(row("bounded_input_truncate", "BoundedInputStream(in,4,false);copyStream",
                    in16, outBuf.toByteArray(), Long.toString(bin.getProcessedBytes())));
        }
        // 7. bounded input, throwing read past bound
        {
            BoundedInputStream bin = new BoundedInputStream(new ByteArrayInputStream(input16), 4, true);
            byte[] buffer = new byte[4];
            StreamUtils.readFully(bin, buffer);
            String outcome;
            try {
                bin.read();
                outcome = "no_error";
            } catch (IOException e) {
                outcome = "out_of_bound";
            }
            lines.add(row("bounded_input_overflow", "BoundedInputStream(in,4,true);read past limit",
                    in16, HexFormat.of().formatHex(new byte[0]), outcome + ":" + bin.getProcessedBytes()));
        }
        // 8. bounded output, truncating write
        {
            ByteArrayOutputStream outBuf = new ByteArrayOutputStream();
            BoundedOutputStream bout = new BoundedOutputStream(outBuf, 4);
            bout.write(input6);
            lines.add(row("bounded_output_truncate", "BoundedOutputStream(out,4);write(6 bytes)",
                    HexFormat.of().formatHex(input6), outBuf.toByteArray(), Long.toString(bout.getProcessedBytes())));
        }
        // 9. counter input: read 3, skip 2 (counted), skip 1 (not counted), copy rest
        {
            byte[] input8 = bytesRange(8);
            CounterInputStream cin = new CounterInputStream(new ByteArrayInputStream(input8));
            byte[] first = new byte[3];
            StreamUtils.readFully(cin, first);
            cin.skip(2);
            cin.setCountSkippedBytes(false);
            cin.skip(1);
            ByteArrayOutputStream rest = new ByteArrayOutputStream();
            StreamUtils.copyStream(cin, rest);
            lines.add(row("counter_input", "CounterInputStream:read3,skip2,countSkipped=false,skip1,rest",
                    HexFormat.of().formatHex(input8), rest.toByteArray(),
                    Long.toString(cin.getCounter().getByteCount())));
        }
        // 10. counter output
        {
            byte[] input5 = bytesRange(5);
            ByteArrayOutputStream outBuf = new ByteArrayOutputStream();
            CounterOutputStream cout = new CounterOutputStream(outBuf);
            cout.write(input5);
            cout.flush();
            lines.add(row("counter_output", "CounterOutputStream;write(5 bytes)",
                    HexFormat.of().formatHex(input5), outBuf.toByteArray(),
                    Long.toString(cout.getCounter().getByteCount())));
        }
        // 11. multi output
        {
            byte[] inputAbc = "abc".getBytes(StandardCharsets.UTF_8);
            ByteArrayOutputStream a = new ByteArrayOutputStream();
            ByteArrayOutputStream b = new ByteArrayOutputStream();
            MultiOutputStream multi = new MultiOutputStream();
            multi.addOutputStream(a);
            multi.addOutputStream(b);
            multi.write(inputAbc);
            multi.flush();
            String result = HexFormat.of().formatHex(a.toByteArray()) + ":" + HexFormat.of().formatHex(b.toByteArray());
            lines.add(row("multi_output", "MultiOutputStream:2 streams;write(abc)",
                    HexFormat.of().formatHex(inputAbc), result, "2"));
        }
        // 12. copyChunk between random access streams
        {
            byte[] src = "0123456789abcdef".getBytes(StandardCharsets.UTF_8);
            byte[] dst = new byte[16];
            StreamUtils.copyChunk(new ByteArrayRais(src), new ByteArrayRaos(dst), 2, 3, 5);
            lines.add(row("copy_chunk", "copyChunk(srcRAIS,dstRAOS,2,3,5)",
                    HexFormat.of().formatHex(src), HexFormat.of().formatHex(dst), "5"));
        }
        // 13. ByteCounter with added counter
        {
            ByteCounter current = new ByteCounter();
            ByteCounter total = new ByteCounter(current);
            current.add(3);
            total.add(2);
            long first = total.getByteCount();
            current.reset();
            long second = total.getByteCount();
            lines.add(row("byte_counter_added", "ByteCounter(total=current);current.add(3);total.add(2);current.reset()",
                    "-", "-", first + ":" + second));
        }
        writeLines(out, lines);
    }

    private static void writeIoThroughput(Path out) throws Exception {
        byte[] input16 = bytesRange(16);
        String in16 = HexFormat.of().formatHex(input16);
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: commons-io ThroughputLimitInputStream behavior within one second quota");
        lines.add(sourceHeader("ThroughputLimitInputStream"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id operation input_hex result_hex value");
        lines.add(String.join("\t", "case_id", "operation", "input_hex", "result_hex", "value"));

        {
            ThroughputLimitInputStream tin =
                    new ThroughputLimitInputStream(new ByteArrayInputStream(input16));
            ByteArrayOutputStream outBuf = new ByteArrayOutputStream();
            long copied = StreamUtils.copyStream(tin, outBuf);
            lines.add(row("unlimited_copy", "ThroughputLimitInputStream(in);copyStream", in16,
                    outBuf.toByteArray(), Long.toString(copied)));
        }
        {
            ThroughputLimitInputStream tin = new ThroughputLimitInputStream(
                    new ByteArrayInputStream(input16), 1000);
            ByteArrayOutputStream outBuf = new ByteArrayOutputStream();
            long copied = StreamUtils.copyStream(tin, outBuf);
            lines.add(row("limited_copy", "ThroughputLimitInputStream(in,1000);copyStream", in16,
                    outBuf.toByteArray(), Long.toString(copied)));
        }
        {
            ThroughputLimitInputStream tin = new ThroughputLimitInputStream(
                    new ByteArrayInputStream(input16), 1000);
            byte[] first4 = new byte[4];
            StreamUtils.readFully(tin, first4);
            int single = tin.read();
            long skipped = tin.skip(2);
            ByteArrayOutputStream rest = new ByteArrayOutputStream();
            long restCopied = StreamUtils.copyStream(tin, rest);
            byte[] result = concatBytes(concatBytes(first4, new byte[] {(byte) single}),
                    rest.toByteArray());
            String value = "4:" + (single >= 0 ? 1 : 0) + ":" + skipped + ":" + restCopied;
            lines.add(row("limited_read_skip", "read4;read1;skip2;copyStream", in16, result, value));
        }
        {
            ThroughputLimitInputStream tin = new ThroughputLimitInputStream(
                    new ByteArrayInputStream(input16), 4);
            byte[] buffer = new byte[16];
            int read = tin.read(buffer);
            byte[] result = new byte[read];
            System.arraycopy(buffer, 0, result, 0, read);
            lines.add(row("limited_caps_read", "ThroughputLimitInputStream(in,4);read(byte[16])",
                    in16, result, Integer.toString(read)));
        }
        {
            ThroughputLimitInputStream tin =
                    new ThroughputLimitInputStream(new ByteArrayInputStream(input16));
            byte[] first2 = new byte[2];
            StreamUtils.readFully(tin, first2);
            tin.setThroughputLimit(1000);
            ByteArrayOutputStream rest = new ByteArrayOutputStream();
            long restCopied = StreamUtils.copyStream(tin, rest);
            byte[] result = concatBytes(first2, rest.toByteArray());
            lines.add(row("limited_set_limit_after_read", "read2;setThroughputLimit(1000);copyStream",
                    in16, result, "2:" + restCopied));
        }
        {
            ThroughputLimitInputStream tin = new ThroughputLimitInputStream(
                    new ByteArrayInputStream(input16), 1000);
            byte[] first4 = new byte[4];
            StreamUtils.readFully(tin, first4);
            byte[] replacement = {10, 11, 12, 13};
            tin.setUnderlyingInputStream(new ByteArrayInputStream(replacement));
            ByteArrayOutputStream rest = new ByteArrayOutputStream();
            long restCopied = StreamUtils.copyStream(tin, rest);
            byte[] result = concatBytes(first4, rest.toByteArray());
            lines.add(row("limited_switch_stream", "read4;setUnderlyingInputStream(4 bytes);copyStream",
                    in16, result, "4:" + restCopied));
        }
        {
            ThroughputLimitInputStream tin = new ThroughputLimitInputStream(
                    new ByteArrayInputStream(input16), 4);
            long skipped = tin.skip(10);
            lines.add(row("limited_caps_skip", "ThroughputLimitInputStream(in,4);skip(10)",
                    in16, "-", Long.toString(skipped)));
        }
        writeLines(out, lines);
    }

    private static String row(String caseId, String operation, String inputHex, byte[] result, String value) {
        return String.join("\t", caseId, operation, inputHex, HexFormat.of().formatHex(result), value);
    }

    private static String row(String caseId, String operation, String inputHex, String resultHex, String value) {
        return String.join("\t", caseId, operation, inputHex, resultHex, value);
    }

    private static final class ByteArrayRais extends RandomAccessInputStream {
        private final byte[] data;
        private int pos;

        ByteArrayRais(byte[] data) {
            this.data = data;
        }

        @Override
        public int read() {
            return pos >= data.length ? -1 : data[pos++] & 0xFF;
        }

        @Override
        public int read(byte[] b, int off, int len) {
            if (pos >= data.length) {
                return -1;
            }
            int n = Math.min(len, data.length - pos);
            System.arraycopy(data, pos, b, off, n);
            pos += n;
            return n;
        }

        @Override
        public void close() {
        }

        @Override
        public long getOffset() {
            return pos;
        }

        @Override
        public long getLength() {
            return data.length;
        }

        @Override
        public void seek(long offset) {
            pos = (int) offset;
        }
    }

    private static final class ByteArrayRaos extends RandomAccessOutputStream {
        private final byte[] data;
        private int pos;

        ByteArrayRaos(byte[] data) {
            this.data = data;
        }

        @Override
        public void write(int b) {
            if (pos < data.length) {
                data[pos] = (byte) b;
            }
            pos++;
        }

        @Override
        public void write(byte[] b) {
            write(b, 0, b.length);
        }

        @Override
        public void write(byte[] b, int off, int len) {
            if (pos + len > data.length) {
                throw new IllegalArgumentException("test buffer overflow");
            }
            System.arraycopy(b, off, data, pos, len);
            pos += len;
        }

        @Override
        public void setLength(long newLength) {
        }

        @Override
        public void close() {
        }

        @Override
        public long getOffset() {
            return pos;
        }

        @Override
        public long getLength() {
            return data.length;
        }

        @Override
        public void seek(long offset) {
            pos = (int) offset;
        }
    }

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


    // ---------------------------------------------------------------- util

    private static final class MimeProbeFile extends DummyFile {
        private final boolean directory;

        MimeProbeFile(String name, boolean directory) throws Exception {
            super(FileURL.getFileURL("file:///probe/" + name));
            this.directory = directory;
        }

        @Override
        public boolean isDirectory() {
            return directory;
        }
    }

    private record ComparatorFile(String name, boolean directory, long size, long date,
            int permissions, String owner, String group) {}

    private static final class ComparatorProbeFile extends DummyFile {
        private final ComparatorFile spec;

        ComparatorProbeFile(ComparatorFile spec) throws Exception {
            super(FileURL.getFileURL("file:///probe/" + spec.name()));
            this.spec = spec;
        }

        @Override
        public boolean isDirectory() {
            return spec.directory();
        }

        @Override
        public long getSize() {
            return spec.size();
        }

        @Override
        public long getDate() {
            return spec.date();
        }

        @Override
        public FilePermissions getPermissions() {
            return new SimpleFilePermissions(spec.permissions(), 0777);
        }

        @Override
        public String getOwner() {
            return spec.owner();
        }

        @Override
        public String getGroup() {
            return spec.group();
        }
    }

    private static void generateUtil(Path dir) throws Exception {
        Files.createDirectories(dir);
        writePathUtilsFixture(dir.resolve("path_utils.tsv"));
        writePathTokenizerFixture(dir.resolve("path_tokenizer.tsv"));
        writeMimeTypesFixture(dir.resolve("mime_types.tsv"));
        writeMacOsSystemFoldersFixture(dir.resolve("macos_system_folders.tsv"));
        writeComparatorFixture(dir.resolve("comparator.tsv"));
        writeResolveFixture(dir.resolve("resolve.tsv"));
    }

    private static void writePathUtilsFixture(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: PathUtils helpers");
        lines.add(sourceHeader("PathUtils (removeLeading/TrailingSeparator, pathEquals, getPathHashCode, removeLeadingFragments, getDepth)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id operation a b separator count result");
        lines.add(String.join("\t", "case_id", "operation", "a", "b", "separator", "count", "result"));

        for (String path : new String[]{"/home/", "\\server", "//home", "home", ""}) {
            addPathUtilsRow(lines, "lead_" + Math.abs(path.hashCode()), "remove_leading_separator",
                    path, null, null, null, PathUtils.removeLeadingSeparator(path));
        }
        String[][] leadSep = {
            {"/home/", "/"}, {"/home/", "\\"}, {"--home--", "--"}, {"--", "--"}, {"home", "--"},
        };
        for (int i = 0; i < leadSep.length; i++) {
            addPathUtilsRow(lines, "lead_sep_" + i, "remove_leading_separator_with",
                    leadSep[i][0], null, leadSep[i][1], null,
                    PathUtils.removeLeadingSeparator(leadSep[i][0], leadSep[i][1]));
        }
        for (String path : new String[]{"/home/", "C:\\home\\", "/home", "", "т"}) {
            addPathUtilsRow(lines, "trail_" + Math.abs(path.hashCode()), "remove_trailing_separator",
                    path, null, null, null, PathUtils.removeTrailingSeparator(path));
        }
        String[][] trailSep = {
            {"/home/", "/"}, {"/home/", "\\"}, {"--home--", "--"}, {"--", "--"}, {"/home", "/"},
        };
        for (int i = 0; i < trailSep.length; i++) {
            addPathUtilsRow(lines, "trail_sep_" + i, "remove_trailing_separator_with",
                    trailSep[i][0], null, trailSep[i][1], null,
                    PathUtils.removeTrailingSeparator(trailSep[i][0], trailSep[i][1]));
        }
        Object[][] equalsCases = {
            {"eq_null_null", null, null, "/"},
            {"eq_null_path", null, "/home", "/"},
            {"eq_path_null", "/home", null, "/"},
            {"eq_trailing_first", "/home/", "/home", "/"},
            {"eq_trailing_second", "/home", "/home/", "/"},
            {"eq_trailing_both", "/home/", "/home/", "/"},
            {"eq_multi_sep", "--home--", "--home", "--"},
            {"eq_multi_sep_rev", "--home", "--home--", "--"},
            {"eq_wrong_sep", "/home/", "/home", "\\"},
            {"eq_prefix", "/", "/home", "/"},
            {"eq_double_sep", "/home//", "/home", "/"},
        };
        for (Object[] c : equalsCases) {
            boolean equals = PathUtils.pathEquals((String) c[1], (String) c[2], (String) c[3]);
            addPathUtilsRow(lines, (String) c[0], "path_equals", (String) c[1], (String) c[2],
                    (String) c[3], null, flag(equals));
        }
        String[][] hashCases = {
            {"/home/user/", "/"}, {"/home/user", "/"}, {"C:\\home\\", "\\"},
            {"C:\\home", "\\"}, {"/home/", "\\"}, {"/home/", "/"}, {"/home/файл/", "/"},
        };
        for (int i = 0; i < hashCases.length; i++) {
            addPathUtilsRow(lines, "hash_" + i, "get_path_hash_code", hashCases[i][0], null,
                    hashCases[i][1], null, Integer.toString(PathUtils.getPathHashCode(hashCases[i][0], hashCases[i][1])));
        }
        Object[][] fragmentCases = {
            {"/home/maxence/", "/", 0}, {"/home/maxence/", "/", 1},
            {"/home/maxence/", "/", 2}, {"/home/maxence/", "/", 3},
            {"/home/maxence/", "\\", 1}, {"home/maxence", "/", 1},
            {"/home/maxence", "/", -1}, {"/a/b", "--", 1}, {"/a/b/c", "", 1},
        };
        for (int i = 0; i < fragmentCases.length; i++) {
            Object[] c = fragmentCases[i];
            addPathUtilsRow(lines, "fragments_" + i, "remove_leading_fragments",
                    (String) c[0], null, (String) c[1], (Integer) c[2],
                    PathUtils.removeLeadingFragments((String) c[0], (String) c[1], (Integer) c[2]));
        }
        String[][] depthCases = {
            {"/", "/"}, {"", "/"}, {"/home", "/"}, {"/home/", "/"}, {"/home/maxence", "/"},
            {"/home/maxence/", "/"}, {"/home/maxence", "\\"}, {"C:", "\\"}, {"C:\\", "\\"},
            {"C:\\home", "\\"}, {"C:\\home\\", "\\"}, {"C:\\home\\maxence", "\\"},
            {"C:\\home\\maxence\\", "\\"}, {"/a", "--"}, {"/домашний/файл", "/"},
        };
        for (int i = 0; i < depthCases.length; i++) {
            int depth = PathUtils.getDepth(depthCases[i][0], depthCases[i][1]);
            addPathUtilsRow(lines, "depth_" + i, "get_depth", depthCases[i][0], null,
                    depthCases[i][1], null, Integer.toString(depth));
        }
        writeLines(out, lines);
    }

    private static void addPathUtilsRow(List<String> lines, String caseId, String operation,
            String a, String b, String separator, Integer count, String result) {
        lines.add(String.join("\t",
                caseId,
                operation,
                field(a),
                field(b),
                field(separator),
                count == null ? "-" : count.toString(),
                field(result)));
    }

    private static void writePathTokenizerFixture(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: PathTokenizer tokens, separators and current path");
        lines.add(sourceHeader("PathTokenizer"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id path separators reverse initial_last_separator initial_current_path tokens");
        lines.add(String.join("\t", "case_id", "path", "separators", "reverse",
                "initial_last_separator", "initial_current_path", "tokens"));
        String[][] cases = {
            {"empty", "", "/\\"},
            {"only_separators", "///", "/\\"},
            {"unix_trailing", "/Users/maxence/Temp/", "/\\"},
            {"unix", "/Users/maxence/Temp", "/\\"},
            {"root", "/", "/\\"},
            {"win_trailing", "C:\\temp\\", "/\\"},
            {"win", "C:\\temp", "/\\"},
            {"win_root", "C:\\", "/\\"},
            {"win_drive", "C:", "/\\"},
            {"mixed", "/C:\\this///is/not\\a\\valid//path//but/we\\let//it\\parse/", "/\\"},
            {"custom_dot", "a/b.c/d.e", "."},
            {"custom_empty", "abc", ""},
        };
        for (String[] c : cases) {
            for (boolean reverse : new boolean[]{false, true}) {
                addTokenizerRow(lines, c[0] + (reverse ? "_rev" : "_fwd"), c[1], c[2], reverse);
            }
        }
        writeLines(out, lines);
    }

    private static void addTokenizerRow(List<String> lines, String caseId, String path,
            String separators, boolean reverse) {
        PathTokenizer tokenizer = new PathTokenizer(path, separators, reverse);
        String initialLast = tokenizer.getLastSeparator();
        String initialCurrent = tokenizer.getCurrentPath();
        StringBuilder trace = new StringBuilder();
        while (tokenizer.hasMoreFilenames()) {
            String name = tokenizer.nextFilename();
            if (trace.length() > 0) {
                trace.append(';');
            }
            trace.append(name).append('|').append(tokenizer.getLastSeparator())
                    .append('|').append(tokenizer.getCurrentPath());
        }
        lines.add(String.join("\t",
                caseId,
                field(path),
                field(separators),
                flag(reverse),
                field(initialLast),
                field(initialCurrent),
                field(trace.toString())));
    }

    private static void writeMimeTypesFixture(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: MimeTypes.getMimeType over embedded mime.types");
        lines.add(sourceHeader("MimeTypes"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id name is_directory mime_type");
        lines.add(String.join("\t", "case_id", "name", "is_directory", "mime_type"));
        Object[][] cases = {
            {"txt", "report.txt", false},
            {"jpg_upper", "photo.JPG", false},
            {"tar", "archive.tar", false},
            {"zip", "app.zip", false},
            {"mp4", "video.mp4", false},
            {"html_mixed", "page.HTM", false},
            {"unknown", "README", false},
            {"trailing_dot", "file.", false},
            {"dotfile", ".bashrc", false},
            {"unknown_ext", "file.unknownext", false},
            {"unicode", "файл.текст", false},
            {"directory", "folder.txt", true},
            {"directory_unknown", "folder", true},
        };
        for (Object[] c : cases) {
            AbstractFile file = new MimeProbeFile((String) c[1], (Boolean) c[2]);
            String mime = MimeTypes.getMimeType(file);
            lines.add(String.join("\t",
                    (String) c[0],
                    field((String) c[1]),
                    flag((Boolean) c[2]),
                    field(mime)));
        }
        writeLines(out, lines);
    }

    private static void writeMacOsSystemFoldersFixture(Path out) throws Exception {
        Field pathField = MacOsSystemFolder.class.getDeclaredField("path");
        pathField.setAccessible(true);
        TreeSet<String> enumPaths = new TreeSet<>();
        for (MacOsSystemFolder folder : MacOsSystemFolder.values()) {
            enumPaths.add((String) pathField.get(folder));
        }
        String[] extras = {
            "/Volumes", "/etc/passwd", "/usr/local", "/usr/bin", "/Network/Servers",
            "/Users/fixture", "/Users/fixture/Documents", "/home/fixture/.Trash", "/bin2",
            "/tmp/foo", "/Temporary Files", "/Users/fixture/Temporary Items/", "/bin/",
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: MacOsSystemFolder system path list (user.home=/Users/fixture)");
        lines.add(sourceHeader("MacOsSystemFolder (enum paths via reflection + extra probes)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: path source is_system");
        lines.add(String.join("\t", "path", "source", "is_system"));
        for (String path : enumPaths) {
            AbstractFile file = FileFactory.getFile(FileURL.getFileURL(path));
            boolean isSystem = MacOsSystemFolder.isSystemFile(file);
            lines.add(String.join("\t", field(path), "enum", flag(isSystem)));
        }
        TreeSet<String> sortedExtras = new TreeSet<>(Arrays.asList(extras));
        for (String path : sortedExtras) {
            AbstractFile file = FileFactory.getFile(FileURL.getFileURL(path));
            boolean isSystem = MacOsSystemFolder.isSystemFile(file);
            lines.add(String.join("\t", field(path), "extra", flag(isSystem)));
        }
        writeLines(out, lines);
    }

    private static void writeComparatorFixture(Path out) throws Exception {
        ComparatorFile[] specs = {
            new ComparatorFile("alpha.txt", false, 500, 1000, 0644, "alice", "staff"),
            new ComparatorFile("beta.txt", false, 100, 2000, 0600, "Bob", "staff"),
            new ComparatorFile("gamma.md", false, 100, 1000, 0755, "charlie", "users"),
            new ComparatorFile("delta.bin", false, -1, 500, 0644, null, "staff"),
            new ComparatorFile("data.csv", false, 50, 1500, 0644, "alice", "users"),
            new ComparatorFile("file1.txt", false, 50, 1500, 0644, "alice", "staff"),
            new ComparatorFile("file2.txt", false, 50, 1500, 0644, "alice", "staff"),
            new ComparatorFile("file10.txt", false, 50, 1500, 0644, "alice", "staff"),
            new ComparatorFile("file02.txt", false, 50, 1500, 0644, "alice", "staff"),
            new ComparatorFile("adir", true, 999, 3000, 0755, "alice", "staff"),
            new ComparatorFile("bdir", true, 10, 4000, 0700, "bob", "staff"),
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: FileComparator sorted order over a fixed file set");
        lines.add(sourceHeader("FileComparator (Locale.US; name set avoids locale-collation differences)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id criterion ascending directories_first mode custom_name_func order");
        lines.add(String.join("\t", "case_id", "criterion", "ascending", "directories_first",
                "mode", "custom_name_func", "order"));
        addComparatorCase(lines, "name_asc_natural", FileComparator.CRITERION.NAME, true, false,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "name_desc_natural", FileComparator.CRITERION.NAME, false, false,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "name_asc_lex", FileComparator.CRITERION.NAME, true, false,
                FileComparator.Mode.LEXICOGRAPHIC, false, specs);
        addComparatorCase(lines, "name_dir_asc", FileComparator.CRITERION.NAME, true, true,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "name_dir_desc", FileComparator.CRITERION.NAME, false, true,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "size_asc", FileComparator.CRITERION.SIZE, true, false,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "size_dir_desc", FileComparator.CRITERION.SIZE, false, true,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "date_asc", FileComparator.CRITERION.DATE, true, false,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "date_desc", FileComparator.CRITERION.DATE, false, false,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "ext_asc", FileComparator.CRITERION.EXTENSION, true, false,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "ext_desc", FileComparator.CRITERION.EXTENSION, false, false,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "perm_asc", FileComparator.CRITERION.PERMISSIONS, true, false,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "owner_asc", FileComparator.CRITERION.OWNER, true, false,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "owner_desc_dir", FileComparator.CRITERION.OWNER, false, true,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "group_asc", FileComparator.CRITERION.GROUP, true, false,
                FileComparator.Mode.NATURAL, false, specs);
        addComparatorCase(lines, "name_custom", FileComparator.CRITERION.NAME, true, false,
                FileComparator.Mode.NATURAL, true, specs);
        addComparatorCase(lines, "name_custom_dir_desc", FileComparator.CRITERION.NAME, false, true,
                FileComparator.Mode.NATURAL, true, specs);
        writeLines(out, lines);
    }

    private static void addComparatorCase(List<String> lines, String caseId,
            FileComparator.CRITERION criterion, boolean ascending, boolean directoriesFirst,
            FileComparator.Mode mode, boolean customName, ComparatorFile[] specs) throws Exception {
        AbstractFile[] files = new AbstractFile[specs.length];
        for (int i = 0; i < specs.length; i++) {
            files[i] = new ComparatorProbeFile(specs[i]);
        }
        Function<AbstractFile, String> nameFunc = customName
                ? f -> f.getName().replace('.', 'z')
                : AbstractFile::getName;
        FileComparator comparator = new FileComparator(criterion, ascending, directoriesFirst,
                nameFunc, Locale.US, mode);
        Arrays.sort(files, comparator);
        StringBuilder order = new StringBuilder();
        for (AbstractFile file : files) {
            if (order.length() > 0) {
                order.append('|');
            }
            order.append(file.getName());
        }
        lines.add(String.join("\t",
                caseId,
                criterion.name(),
                flag(ascending),
                flag(directoriesFirst),
                mode.name(),
                flag(customName),
                field(order.toString())));
    }

    private static void writeResolveFixture(Path out) throws Exception {
        Path root = Files.createTempDirectory("mc-fixtures-util-");
        try {
            Files.createDirectories(root.resolve("folder/sub"));
            Files.writeString(root.resolve("folder/existing.txt"), "x", StandardCharsets.UTF_8);
            Files.writeString(root.resolve("folder/archive.zip"), "x", StandardCharsets.UTF_8);
            AbstractFile baseFolder = FileFactory.getFile(root.resolve("folder").toString());
            AbstractFile baseParent = baseFolder.getParent();
            AbstractFile baseRoot = baseFolder.getRoot();
            String absFolder = root.resolve("folder").toString();
            String absExisting = root.resolve("folder/existing.txt").toString();
            String absNew = root.resolve("folder/new.txt").toString();
            String absMissing = root.resolve("missing/new.txt").toString();
            String absRootDir = root.toString();

            List<String[]> cases = new ArrayList<>();
            cases.add(new String[]{"abs_folder_base_root", absFolder, "root", "-"});
            cases.add(new String[]{"abs_folder_no_base", absFolder, "-", "-"});
            cases.add(new String[]{"abs_root_folder", absRootDir, "root", "-"});
            cases.add(new String[]{"dot_base", ".", "folder", "-"});
            cases.add(new String[]{"dot_slash_base", "./", "folder", "-"});
            cases.add(new String[]{"relative_name_parent", "folder", "parent", "-"});
            cases.add(new String[]{"relative_name_slash_parent", "folder/", "parent", "-"});
            cases.add(new String[]{"dot_relative_parent", "./folder", "parent", "-"});
            cases.add(new String[]{"abs_existing_file", absExisting, "root", "-"});
            cases.add(new String[]{"relative_existing_file", "existing.txt", "folder", "-"});
            cases.add(new String[]{"dot_existing_file", "./existing.txt", "folder", "-"});
            cases.add(new String[]{"abs_new_file", absNew, "root", "-"});
            cases.add(new String[]{"relative_new_file", "new.txt", "folder", "-"});
            cases.add(new String[]{"dot_new_file", "./new.txt", "folder", "-"});
            cases.add(new String[]{"relative_sub_folder", "sub", "folder", "-"});
            cases.add(new String[]{"relative_sub_folder_slash", "sub/", "folder", "-"});
            cases.add(new String[]{"relative_canonical_dotdot", "sub/../existing.txt", "folder", "-"});
            cases.add(new String[]{"empty_relative", "", "folder", "-"});
            cases.add(new String[]{"new_file_with_parent_arg", "new.txt", "folder", "folder"});
            cases.add(new String[]{"invalid_missing_parent", "missing/new.txt", "folder", "-"});
            cases.add(new String[]{"invalid_relative_no_base", "new.txt", "-", "-"});
            cases.add(new String[]{"invalid_abs_missing_parent", absMissing, "root", "-"});
            cases.add(new String[]{"new_file_under_file_parent", "existing.txt/child.txt", "folder", "-"});
            cases.add(new String[]{"new_dir_trailing_slash", "newdir/", "folder", "-"});

            List<String> lines = new ArrayList<>();
            lines.add("# fixture: PathUtils.resolveDestination outcomes");
            lines.add(sourceHeader("PathUtils.resolveDestination over a temporary directory tree"));
            lines.add("# regenerated_by: scripts/gen-fixtures.sh");
            lines.add("# tree: <ROOT>/folder/{sub/, existing.txt, archive.zip}");
            lines.add("# columns: case_id input base parent status type dest folder");
            lines.add(String.join("\t", "case_id", "input", "base", "parent", "status",
                    "type", "dest", "folder"));
            for (String[] c : cases) {
                AbstractFile base = switch (c[2]) {
                    case "folder" -> baseFolder;
                    case "parent" -> baseParent;
                    case "root" -> baseRoot;
                    default -> null;
                };
                AbstractFile parent = "folder".equals(c[3]) ? baseFolder : null;
                PathUtils.ResolvedDestination resolved = parent == null
                        ? PathUtils.resolveDestination(c[1], base)
                        : PathUtils.resolveDestination(c[1], base, parent);
                String status;
                String type = "-";
                String dest = "-";
                String folder = "-";
                if (resolved == null) {
                    status = "none";
                } else {
                    status = "ok";
                    type = resolved.getDestinationType().name();
                    dest = normalizeLocalPath(resolved.getDestinationFile().getAbsolutePath(), root);
                    folder = normalizeLocalPath(resolved.getDestinationFolder().getAbsolutePath(), root);
                }
                lines.add(String.join("\t",
                        c[0],
                        field(normalizeLocalPath(c[1], root)),
                        c[2],
                        c[3],
                        status,
                        type,
                        field(dest),
                        field(folder)));
            }
            writeLines(out, lines);
        } finally {
            deleteRecursively(root);
        }
    }

    // --------------------------------------------------------------- command

    private static void generateCommand(Path dir) throws Exception {
        Files.createDirectories(dir);
        String cwd = new File(System.getProperty("user.dir")).getAbsolutePath();
        writeCommandTokens(dir.resolve("tokens.tsv"), cwd);
        writeCommandLegacyXml(dir);
        writeCommandYamlFixtures(dir);
        writeAssociationFixtures(dir);
    }

    private static String commandTypeName(CommandType type) {
        if (type == CommandType.SYSTEM_COMMAND) {
            return "system";
        }
        if (type == CommandType.INVISIBLE_COMMAND) {
            return "invisible";
        }
        return "normal";
    }

    private static void resetCommandManager() throws Exception {
        setStaticField("commandsFile", null);
        setStaticField("associationFile", null);
        setStaticField("defaultCommand", null);
        setStaticBoolean("wereCommandsModified", false);
        setStaticBoolean("wereAssociationsModified", false);
        clearStaticCollection("commands");
        clearStaticCollection("associations");
        clearStaticCollection("systemAssociations");
    }

    private static void setStaticField(String name, Object value) throws Exception {
        Field field = CommandManager.class.getDeclaredField(name);
        field.setAccessible(true);
        field.set(null, value);
    }

    private static void setStaticBoolean(String name, boolean value) throws Exception {
        Field field = CommandManager.class.getDeclaredField(name);
        field.setAccessible(true);
        field.setBoolean(null, value);
    }

    private static void clearStaticCollection(String name) throws Exception {
        Field field = CommandManager.class.getDeclaredField(name);
        field.setAccessible(true);
        Object value = field.get(null);
        if (value instanceof Map<?, ?> map) {
            map.clear();
        } else if (value instanceof java.util.Collection<?> collection) {
            collection.clear();
        }
    }

    private static final class CommandProbeBuilder implements CommandBuilder {
        final List<String> rows = new ArrayList<>();

        public void startBuilding() {}

        public void endBuilding() {}

        public void addCommand(Command command) {
            rows.add(String.join("\t",
                    field(command.getAlias()),
                    field(command.getDisplayName()),
                    field(command.getCommand()),
                    commandTypeName(command.getType())));
        }
    }

    private static final class AssociationProbeBuilder implements AssociationBuilder {
        final List<String> rows = new ArrayList<>();

        private void add(String event, String value1, String value2) {
            rows.add(String.join("\t",
                    Integer.toString(rows.size() + 1), event, value1, value2));
        }

        public void startBuilding() { add("start_building", "-", "-"); }

        public void endBuilding() { add("end_building", "-", "-"); }

        public void startAssociation(String command) {
            add("start_association", field(command), "-");
        }

        public void endAssociation() { add("end_association", "-", "-"); }

        public void setMask(String mask, boolean caseSensitive) {
            add("set_mask", field(mask), Boolean.toString(caseSensitive));
        }

        public void setIsSymlink(boolean isSymlink) {
            add("set_is_symlink", Boolean.toString(isSymlink), "-");
        }

        public void setIsHidden(boolean isHidden) {
            add("set_is_hidden", Boolean.toString(isHidden), "-");
        }

        public void setIsReadable(boolean isReadable) {
            add("set_is_readable", Boolean.toString(isReadable), "-");
        }

        public void setIsWritable(boolean isWritable) {
            add("set_is_writable", Boolean.toString(isWritable), "-");
        }

        public void setIsExecutable(boolean isExecutable) {
            add("set_is_executable", Boolean.toString(isExecutable), "-");
        }
    }

    private static void writeCommandTokens(Path out, String cwd) throws Exception {
        AbstractFile home = fixtureFile("unknown://host/home/user", "-");
        AbstractFile text = fixtureFile("unknown://host/home/user/test.txt", "-");
        text.setParent(home);
        AbstractFile archive = fixtureFile("unknown://host/home/user/archive.tar.gz", "-");
        archive.setParent(home);
        AbstractFile readme = fixtureFile("unknown://host/home/user/README", "-");
        readme.setParent(home);
        AbstractFile orphan = fixtureFile("unknown://host/orphan.txt", "-");
        AbstractFile directory = fixtureFile("unknown://host/home/user/dir", "-");
        directory.setParent(home);
        AbstractFile[] files = { text, archive, readme, orphan, directory };

        List<String> lines = new ArrayList<>();
        lines.add("# fixture: Command.getTokens tokenisation and keyword substitution");
        lines.add(sourceHeader("Command.getTokens(String, AbstractFile[]), hasSelectedFileKeyword"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# files (DummyFile over FileURL): 0=test.txt 1=archive.tar.gz 2=README 3=orphan 4=dir");
        lines.add("# columns: case_id command files cwd tokens has_selected_keyword");
        lines.add(String.join("\t", "case_id", "command", "files", "cwd", "tokens",
                "has_selected_keyword"));
        String[][] cases = {
                { "no_sub_simple", "ls -la", "-" },
                { "no_sub_quotes", "ls \"- l a\"", "-" },
                { "no_sub_escape_quote", "ls \\\"- l a", "-" },
                { "no_sub_escape_space", "ls My\\ Documents", "-" },
                { "no_sub_complex", "/usr/bin/find . -name \\\\*.java -exec sh -c \"echo {}; wc {}\" \\\\;", "-" },
                { "no_sub_illegal", "ls $a $", "-" },
                { "no_sub_empty", "", "-" },
                { "no_sub_spaces", "   ", "-" },
                { "no_sub_trailing_backslash", "ls \\", "-" },
                { "no_sub_keywords_untouched", "ls $f $n $j", "-" },
                { "single_f", "$f", "0" },
                { "single_n", "$n", "0" },
                { "single_e", "$e", "0" },
                { "single_b", "$b", "0" },
                { "single_p", "$p", "0" },
                { "single_j", "$j", "0" },
                { "single_embedded", "ls$fla", "0" },
                { "single_quoted", "ls \"$f\"", "0" },
                { "single_escaped_keyword", "ls \\$f", "0" },
                { "single_archive_e", "$e", "1" },
                { "single_noext_e", "$e", "2" },
                { "single_noext_b", "$b", "2" },
                { "single_orphan_p", "$p", "3" },
                { "single_dir_e", "$e", "4" },
                { "single_dir_p", "$p", "4" },
                { "all_f", "$f", "all" },
                { "all_n", "$n", "all" },
                { "all_quoted_f", "ls \"$f\"", "all" },
                { "all_ls_f", "ls $f", "all" },
                { "all_j", "$j", "all" },
                { "all_mixed", "cmd $n -x $e", "all" },
                { "all_embedded", "ls$fla", "all" },
                { "has_f", "$f", "-" },
                { "has_fx", "ls $fx", "-" },
                { "has_n", "x $n", "-" },
                { "has_e", "$e", "-" },
                { "has_b", "$b", "-" },
                { "has_p", "$p", "-" },
                { "has_j", "$j", "-" },
                { "has_a", "$a", "-" },
                { "has_quoted", "\"$f\"", "-" },
                { "has_embedded", "ls$f", "-" },
                { "has_literal", "ls", "-" },
        };
        for (String[] c : cases) {
            Command probe = new Command("alias", c[1]);
            String[] tokens;
            switch (c[2]) {
                case "-" -> tokens = Command.getTokens(c[1]);
                case "all" -> tokens = probe.getTokens(c[1], files);
                default -> tokens = probe.getTokens(c[1], files[Integer.parseInt(c[2])]);
            }
            StringBuilder joined = new StringBuilder();
            for (int i = 0; i < tokens.length; i++) {
                if (i > 0) {
                    joined.append('|');
                }
                joined.append(field(tokens[i]));
            }
            lines.add(String.join("\t",
                    c[0],
                    field(c[1]),
                    c[2],
                    field(cwd),
                    joined.toString(),
                    probe.hasSelectedFileKeyword() ? "1" : "0"));
        }
        writeLines(out, lines);
    }

    private static void writeCommandLegacyXml(Path dir) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: CommandReader.read commands.xml");
        lines.add(sourceHeader("CommandReader/CommandBuilder"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# input: command/commands-legacy.xml");
        lines.add("# columns: alias display command type");
        lines.add(String.join("\t", "alias", "display", "command", "type"));
        CommandProbeBuilder builder = new CommandProbeBuilder();
        try (InputStream in = Files.newInputStream(dir.resolve("commands-legacy.xml"))) {
            CommandReader.read(in, builder);
        }
        lines.addAll(builder.rows);
        writeLines(dir.resolve("commands_xml.tsv"), lines);
    }

    private static void writeCommandYamlFixtures(Path dir) throws Exception {
        resetCommandManager();
        Path tempEmpty = Files.createTempFile("mc-commands-empty", ".yaml");
        try {
            CommandManager.setCommandFile(tempEmpty.toFile());
            setStaticBoolean("wereCommandsModified", true);
            CommandManager.writeCommands();
            Files.writeString(dir.resolve("commands_empty.yaml"),
                    Files.readString(tempEmpty), StandardCharsets.UTF_8);
        } finally {
            Files.deleteIfExists(tempEmpty);
        }

        resetCommandManager();
        CommandManager.setCommandFile(dir.resolve("commands.yaml").toFile());
        CommandManager.loadCommands();
        List<String> loaded = new ArrayList<>();
        loaded.add("# fixture: CommandManager.loadCommands(commands.yaml)");
        loaded.add(sourceHeader("CommandManager.loadCommands, CommandManager.commands"));
        loaded.add("# regenerated_by: scripts/gen-fixtures.sh");
        loaded.add("# input: command/commands.yaml");
        loaded.add("# columns: alias display command type");
        loaded.add(String.join("\t", "alias", "display", "command", "type"));
        for (Command command : CommandManager.commands()) {
            loaded.add(String.join("\t",
                    field(command.getAlias()),
                    field(command.getDisplayName()),
                    field(command.getCommand()),
                    commandTypeName(command.getType())));
        }
        writeLines(dir.resolve("commands_loaded.tsv"), loaded);

        resetCommandManager();
        CommandManager.registerCommand(new Command("extraNormal", "custom $f"));
        CommandManager.registerCommand(new Command("extraSystem", "system $f",
                CommandType.SYSTEM_COMMAND, "System Display"));
        CommandManager.registerCommand(new Command("extraInvisible", "true",
                CommandType.INVISIBLE_COMMAND, "Null"));
        CommandManager.registerCommand(new Command("extraQuoted",
                "sed -e 's/a/b/' \"$f\" # note: x"));
        CommandManager.registerCommand(new Command("extraBlock", "line1\nline2"));
        CommandManager.registerCommand(new Command("extraClip", "line1\nline2\n"));
        CommandManager.registerCommand(new Command("extraEmpty", ""));
        Path tempWrite = Files.createTempFile("mc-commands-write", ".yaml");
        try {
            CommandManager.setCommandFile(tempWrite.toFile());
            CommandManager.writeCommands();
            Files.writeString(dir.resolve("commands_written.yaml"),
                    Files.readString(tempWrite), StandardCharsets.UTF_8);
        } finally {
            Files.deleteIfExists(tempWrite);
        }
    }

    private static void writeAssociationFixtures(Path dir) throws Exception {
        List<String> events = new ArrayList<>();
        events.add("# fixture: AssociationReader events on associations.xml");
        events.add(sourceHeader("AssociationReader/AssociationBuilder"));
        events.add("# regenerated_by: scripts/gen-fixtures.sh");
        events.add("# input: command/associations.xml");
        events.add("# columns: seq event value1 value2");
        events.add(String.join("\t", "seq", "event", "value1", "value2"));
        AssociationProbeBuilder probe = new AssociationProbeBuilder();
        try (InputStream in = Files.newInputStream(dir.resolve("associations.xml"))) {
            AssociationReader.read(in, probe);
        }
        events.addAll(probe.rows);
        writeLines(dir.resolve("associations_events.tsv"), events);

        resetCommandManager();
        CommandManager.registerDefaultCommand(new Command("open", "open $f",
                CommandType.SYSTEM_COMMAND));
        CommandManager.registerDefaultCommand(new Command("view", "view $f",
                CommandType.SYSTEM_COMMAND));
        CommandManager.registerDefaultCommand(new Command("edit", "edit $f",
                CommandType.SYSTEM_COMMAND));
        CommandManager.setAssociationFile(dir.resolve("associations.xml").toFile());
        CommandManager.loadAssociations();
        ByteArrayOutputStream output = new ByteArrayOutputStream();
        CommandManager.buildAssociations(new AssociationWriter(output));
        Files.writeString(dir.resolve("associations_written.xml"),
                output.toString(StandardCharsets.UTF_8), StandardCharsets.UTF_8);
    }


    // -------------------------------------------------------------------- job

    // --------------------------------------------------------- location (8.6)

    private static void generateLocation(Path dir) throws Exception {
        // Инициализирует Translator до загрузки BrowseLocationThreadAction:
        // имя действия берётся из словаря при инициализации enum.
        new TranslationServiceProvider();
        Files.createDirectories(dir);
        writeLocationNullableFile(dir.resolve("nullable_file.tsv"));
        writeLocationWorkableFolder(dir.resolve("workable_folder.tsv"));
        writeLocationGlobalHistory(dir.resolve("global_history.tsv"));
        writeLocationLocalHistory(dir.resolve("local_history.tsv"));
        writeLocationActions(dir.resolve("browse_actions.tsv"));
    }

    private static String probeError(Throwable error) {
        Throwable cause = error;
        if (cause instanceof java.lang.reflect.InvocationTargetException ite
                && ite.getTargetException() != null) {
            cause = ite.getTargetException();
        }
        if (cause instanceof com.mucommander.commons.file.UnsupportedFileOperationException ufoe) {
            return "unsupported:" + ufoe.getFileOperation().name();
        }
        return "error:" + cause.getClass().getSimpleName();
    }

    private static void probeRow(List<String> lines, String name,
            java.util.concurrent.Callable<String> call) {
        String value;
        try {
            value = field(call.call());
        } catch (Throwable t) {
            value = probeError(t);
        }
        lines.add(name + "\t" + value);
    }

    private static void writeLocationNullableFile(Path out) throws Exception {
        Constructor<?> constructor = Class.forName("com.mucommander.core.NullableFile")
                .getDeclaredConstructor(FileURL.class);
        constructor.setAccessible(true);
        FileURL url = FileURL.getFileURL("file:///nonexistent/path/missing.txt");
        AbstractFile file = (AbstractFile) constructor.newInstance(url);
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: NullableFile (AbstractFile for non existing files) behaviour");
        lines.add(sourceHeader("com.mucommander.core.NullableFile (file:///nonexistent/path/missing.txt)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: probe value ('ok' / 'unsupported:<op>' / 'error:<exception>' / value)");
        lines.add("probe\tvalue");
        probeRow(lines, "url", () -> file.getURL().toString());
        probeRow(lines, "name", () -> file.getName());
        probeRow(lines, "extension", () -> file.getExtension());
        probeRow(lines, "base_name", () -> file.getBaseName());
        probeRow(lines, "absolute_path", () -> file.getAbsolutePath());
        probeRow(lines, "absolute_path_no_sep", () -> file.getAbsolutePath(false));
        probeRow(lines, "canonical_path", () -> file.getCanonicalPath());
        probeRow(lines, "canonical_path_no_sep", () -> file.getCanonicalPath(false));
        probeRow(lines, "exists", () -> flag(file.exists()));
        probeRow(lines, "is_directory", () -> flag(file.isDirectory()));
        probeRow(lines, "is_symlink", () -> flag(file.isSymlink()));
        probeRow(lines, "is_archive", () -> flag(file.isArchive()));
        probeRow(lines, "is_system", () -> flag(file.isSystem()));
        probeRow(lines, "is_hidden", () -> flag(file.isHidden()));
        probeRow(lines, "is_browsable", () -> flag(file.isBrowsable()));
        probeRow(lines, "can_read", () -> flag(file.canRead()));
        probeRow(lines, "can_get_owner", () -> flag(file.canGetOwner()));
        probeRow(lines, "can_get_group", () -> flag(file.canGetGroup()));
        probeRow(lines, "owner", () -> file.getOwner());
        probeRow(lines, "group", () -> file.getGroup());
        probeRow(lines, "size", () -> Long.toString(file.getSize()));
        probeRow(lines, "date", () -> Long.toString(file.getDate()));
        probeRow(lines, "parent", () -> {
            AbstractFile parent = file.getParent();
            return parent == null ? "-" : parent.getAbsolutePath();
        });
        probeRow(lines, "root", () -> {
            AbstractFile root = file.getRoot();
            return root == null ? "-" : root.getAbsolutePath();
        });
        probeRow(lines, "permissions", () -> {
            FilePermissions permissions = file.getPermissions();
            return permissions == null ? "-" : Integer.toString(permissions.getIntValue());
        });
        probeRow(lines, "changeable_permissions", () -> {
            PermissionBits bits = file.getChangeablePermissions();
            return bits == null ? "-" : Integer.toString(bits.getIntValue());
        });
        probeRow(lines, "custom_extension", () -> file.getCustomExtension());
        probeRow(lines, "underlying_object", () -> {
            Object underlying = file.getUnderlyingFileObject();
            return underlying == null ? "-" : underlying.toString();
        });
        probeRow(lines, "set_parent_then_parent", () -> {
            file.setParent(FileFactory.getFile("/nonexistent/parent"));
            AbstractFile parent = file.getParent();
            return parent == null ? "-" : parent.getAbsolutePath();
        });
        for (FileOperation operation : FileOperation.values()) {
            probeRow(lines, "supports_" + operation.name(),
                    () -> flag(file.isFileOperationSupported(operation)));
        }
        AbstractFile other = FileFactory.getFile("/nonexistent/target");
        probeRow(lines, "input_stream", () -> {
            file.getInputStream().close();
            return "ok";
        });
        probeRow(lines, "output_stream", () -> {
            file.getOutputStream().close();
            return "ok";
        });
        probeRow(lines, "append_output_stream", () -> {
            file.getAppendOutputStream().close();
            return "ok";
        });
        probeRow(lines, "random_access_input_stream", () -> {
            file.getRandomAccessInputStream().close();
            return "ok";
        });
        probeRow(lines, "random_access_output_stream", () -> {
            file.getRandomAccessOutputStream().close();
            return "ok";
        });
        probeRow(lines, "delete", () -> {
            file.delete();
            return "ok";
        });
        probeRow(lines, "mkdir", () -> {
            file.mkdir();
            return "ok";
        });
        probeRow(lines, "change_date", () -> {
            file.changeDate(1234567890000L);
            return "ok";
        });
        probeRow(lines, "change_permission", () -> {
            file.changePermission(PermissionAccess.USER, PermissionType.READ, true);
            return "ok";
        });
        probeRow(lines, "copy_remotely_to", () -> {
            file.copyRemotelyTo(other);
            return "ok";
        });
        probeRow(lines, "free_space", () -> Long.toString(file.getFreeSpace()));
        probeRow(lines, "total_space", () -> Long.toString(file.getTotalSpace()));
        probeRow(lines, "ls", () -> {
            file.ls();
            return "ok";
        });
        probeRow(lines, "rename_to", () -> {
            file.renameTo(other);
            return "ok";
        });
        writeLines(out, lines);
    }

    private static void writeLocationWorkableFolder(Path out) throws Exception {
        Path temp = Files.createTempDirectory("mc-workable-");
        try {
            Files.createDirectories(temp.resolve("existing/sub"));
            Method method = com.mucommander.core.LocationChanger.class
                    .getDeclaredMethod("getWorkableFolder", AbstractFile.class);
            method.setAccessible(true);
            Object changer = com.mucommander.core.LocationChanger.class
                    .getDeclaredConstructor(
                            com.mucommander.ui.main.MainFrame.class,
                            com.mucommander.ui.main.FolderPanel.class,
                            com.mucommander.ui.event.LocationManager.class)
                    .newInstance(null, null, null);
            String[][] cases = {
                    { "missing_leaf", "existing/missing" },
                    { "missing_deep", "existing/missing/deep/leaf" },
                    { "missing_top", "missing/top" },
                    { "under_sub", "existing/sub/nope.txt" },
                    { "relative_not_exists", "nope" },
            };
            List<String> lines = new ArrayList<>();
            lines.add("# fixture: LocationChanger.getWorkableFolder for non existing local folders");
            lines.add(sourceHeader("com.mucommander.core.LocationChanger.getWorkableFolder (LocalFile)"));
            lines.add("# regenerated_by: scripts/gen-fixtures.sh");
            lines.add("# input: existing/ and existing/sub/ directories under <TMP>; missing paths are not created");
            lines.add("# columns: case_id input result exists is_directory");
            lines.add("case_id\tinput\tresult\texists\tis_directory");
            String tempPrefix = temp.toString();
            for (String[] c : cases) {
                AbstractFile folder = FileFactory.getFile(temp.resolve(c[1]).toString());
                AbstractFile result = (AbstractFile) method.invoke(changer, folder);
                String path = result.getAbsolutePath().replace(tempPrefix, "<TMP>");
                lines.add(String.join("\t",
                        c[0],
                        c[1],
                        path,
                        flag(result.exists()),
                        flag(result.isDirectory())));
            }
            writeLines(out, lines);
        } finally {
            deleteRecursively(temp);
        }
    }

    private static void writeLocationGlobalHistory(Path out) throws Exception {
        com.mucommander.core.GlobalLocationHistory history =
                com.mucommander.core.GlobalLocationHistory.Instance();
        Field field = com.mucommander.core.GlobalLocationHistory.class
                .getDeclaredField("history");
        field.setAccessible(true);
        java.util.Set<?> backing = (java.util.Set<?>) field.get(history);
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: GlobalLocationHistory locationChanged ordering and capacity");
        lines.add(sourceHeader("com.mucommander.core.GlobalLocationHistory"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: step action input history contains contains_url");
        lines.add("# actions: changed (one location), filled_through (loc-1..loc-N), query, clear, history_copy_cleared");
        lines.add("step\taction\tinput\thistory\tcontains\tcontains_url");
        int step = 0;
        String[] feeds = { "file:///a/", "file:///b/", "file:///a/", "file:///c/" };
        for (String feed : feeds) {
            history.locationChanged(new com.mucommander.ui.event.LocationEvent(
                    FileURL.getFileURL(feed)));
            lines.add(globalHistoryRow(step++, "changed", feed, history, feed));
        }
        lines.add(globalHistoryRow(step++, "query", "file:///b/", history, "file:///b/"));
        lines.add(globalHistoryRow(step++, "query", "file:///z/", history, "file:///z/"));
        backing.clear();
        lines.add(globalHistoryRow(step++, "clear", "-", history, "file:///a/"));
        for (int i = 0; i < 105; i++) {
            String feed = "file:///loc-" + i + "/";
            history.locationChanged(new com.mucommander.ui.event.LocationEvent(
                    FileURL.getFileURL(feed)));
            if (i == 0) {
                lines.add(globalHistoryRow(step++, "changed", feed, history, feed));
            } else if (i == 99 || i == 100 || i == 104) {
                // Строка «догружает» все промежуточные локации до указанной включительно.
                lines.add(globalHistoryRow(step++, "filled_through", feed, history, feed));
            }
        }
        lines.add(globalHistoryRow(step++, "query", "file:///loc-0/", history, "file:///loc-0/"));
        lines.add(globalHistoryRow(step++, "query", "file:///loc-4/", history, "file:///loc-4/"));
        lines.add(globalHistoryRow(step++, "query", "file:///loc-5/", history, "file:///loc-5/"));
        // Повторный вызов getHistory() возвращает копию: изменение списка не влияет на историю.
        List<FileURL> copy = history.getHistory();
        copy.clear();
        lines.add(globalHistoryRow(step, "history_copy_cleared", "-", history, "file:///loc-104/"));
        backing.clear();
        writeLines(out, lines);
    }

    private static String globalHistoryRow(int step, String action, String input,
            com.mucommander.core.GlobalLocationHistory history, String containsUrl) throws Exception {
        List<String> urls = new ArrayList<>();
        for (FileURL url : history.getHistory()) {
            urls.add(url.toString());
        }
        return String.join("\t",
                Integer.toString(step),
                action,
                input,
                urls.isEmpty() ? "-" : String.join(";", urls),
                flag(history.contains(FileURL.getFileURL(containsUrl))),
                containsUrl);
    }

    private static void writeLocationLocalHistory(Path out) throws Exception {
        Path temp = Files.createTempDirectory("mc-local-history-");
        try {
            Path work = temp.resolve("work");
            Files.createDirectories(work);
            Files.writeString(work.resolve("file.txt"), "x", StandardCharsets.UTF_8);
            String workUrl = work.toUri().toString();
            String fileUrl = work.resolve("file.txt").toUri().toString();
            com.mucommander.core.LocalLocationHistory history =
                    new com.mucommander.core.LocalLocationHistory(null);
            List<String> lines = new ArrayList<>();
            lines.add("# fixture: LocalLocationHistory tryToAddToHistory / back-forward / lastRecallableFolder");
            lines.add(sourceHeader("com.mucommander.core.LocalLocationHistory (FolderPanel = null)"));
            lines.add("# regenerated_by: scripts/gen-fixtures.sh");
            lines.add("# input: <TMP>/work/ (directory) and <TMP>/work/file.txt (file) exist");
            lines.add("# columns: step action input has_back has_forward back_folders forward_folders history_contains last_recallable");
            lines.add("step\taction\tinput\thas_back\thas_forward\tback_folders\tforward_folders\thistory_contains\tlast_recallable");
            int step = 0;
            step = localHistoryRow(lines, history, step, "add", "file:///a/", temp);
            step = localHistoryRow(lines, history, step, "add", "file:///a/", temp);
            step = localHistoryRow(lines, history, step, "add", "file:///a", temp);
            step = localHistoryRow(lines, history, step, "add", "file:///a/", temp);
            step = localHistoryRow(lines, history, step, "add", "file:///b/", temp);
            step = localHistoryRow(lines, history, step, "add", "file:///c/", temp);
            step = localHistoryRow(lines, history, step, "add", "file:///b/", temp);
            step = localHistoryRow(lines, history, step, "add", workUrl, temp);
            step = localHistoryRow(lines, history, step, "add", "file:///nonexistent/dir/", temp);
            step = localHistoryRow(lines, history, step, "add", fileUrl, temp);
            step = localHistoryRow(lines, history, step, "add", "ftp://host/dir/", temp);
            step = localHistoryRow(lines, history, step, "add", workUrl, temp);
            for (int i = 0; i < 10; i++) {
                step = localHistoryRow(lines, history, step, "add", "file:///seq/" + i + "/", temp);
            }
            for (int i = 0; i < 105; i++) {
                history.tryToAddToHistory(FileURL.getFileURL("file:///cap/" + i + "/"));
            }
            step = localHistoryRow(lines, history, step, "fill", "file:///cap/104/", temp);
            step = localHistoryRow(lines, history, step, "query", "file:///cap/4/", temp);
            step = localHistoryRow(lines, history, step, "query", "file:///cap/5/", temp);
            step = localHistoryRow(lines, history, step, "query", "file:///a/", temp);
            writeLines(out, lines);
        } finally {
            deleteRecursively(temp);
        }
    }

    private static int localHistoryRow(List<String> lines,
            com.mucommander.core.LocalLocationHistory history, int step, String action,
            String input, Path temp) throws Exception {
        FileURL url = FileURL.getFileURL(input);
        if ("add".equals(action)) {
            history.tryToAddToHistory(url);
        }
        String tempPrefix = temp.toString();
        List<String> back = new ArrayList<>();
        for (FileURL u : history.getBackFolders()) {
            back.add(u.toString().replace(tempPrefix, "<TMP>"));
        }
        List<String> forward = new ArrayList<>();
        for (FileURL u : history.getForwardFolders()) {
            forward.add(u.toString().replace(tempPrefix, "<TMP>"));
        }
        String recallable = history.getLastRecallableFolder();
        if (recallable != null) {
            recallable = recallable.replace(tempPrefix, "<TMP>");
        }
        lines.add(String.join("\t",
                Integer.toString(step),
                action,
                input.replace(tempPrefix, "<TMP>"),
                flag(history.hasBackFolder()),
                flag(history.hasForwardFolder()),
                back.isEmpty() ? "-" : String.join(";", back),
                forward.isEmpty() ? "-" : String.join(";", forward),
                flag(history.historyContains(url)),
                recallable == null ? "-" : escapeField(recallable)));
        return step + 1;
    }

    private static void writeLocationActions(Path out) throws Exception {
        String[][] cases = {
                { com.mucommander.core.BrowseLocationThread.BrowseLocationThreadAction.CANCEL.name(), "cancel" },
                { com.mucommander.core.BrowseLocationThread.BrowseLocationThreadAction.BROWSE.name(), "browse" },
                { com.mucommander.core.BrowseLocationThread.BrowseLocationThreadAction.DOWNLOAD.name(), "download" },
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: BrowseLocationThreadAction keys and localized action names");
        lines.add(sourceHeader("BrowseLocationThread.BrowseLocationThreadAction (locale=en)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: enum_name action_key action_name");
        lines.add("enum_name\taction_key\taction_name");
        for (String[] c : cases) {
            com.mucommander.core.BrowseLocationThread.BrowseLocationThreadAction action =
                    com.mucommander.core.BrowseLocationThread.BrowseLocationThreadAction.valueOf(c[0]);
            lines.add(String.join("\t", c[0], c[1], field(action.getActionName())));
        }
        writeLines(out, lines);
    }

    private static void generateJob(Path dir) throws Exception {
        // Инициализирует Translator до загрузки FileJobAction/DurationFormat:
        // их статические поля берут строки словаря при инициализации класса.
        new TranslationServiceProvider();
        Files.createDirectories(dir);
        writeJobActions(dir.resolve("actions.tsv"));
        writeJobCollisions(dir.resolve("collisions.tsv"));
        writeJobProgress(dir.resolve("progress.tsv"));
        writeJobStatus(dir.resolve("status.tsv"));
        writeJobCollisionActions(dir.resolve("collision_actions.tsv"));
        writeJobImplStatus(dir.resolve("impl_status.tsv"));
    }

    private static void writeJobCollisionActions(Path out) throws Exception {
        Object[][] cases = {
                { FileCollisionDialog.FileCollisionAction.ASK, "ask" },
                { FileCollisionDialog.FileCollisionAction.CANCEL, "cancel" },
                { FileCollisionDialog.FileCollisionAction.SKIP, "skip" },
                { FileCollisionDialog.FileCollisionAction.OVERWRITE, "overwrite" },
                { FileCollisionDialog.FileCollisionAction.OVERWRITE_IF_OLDER, "overwrite_if_older" },
                { FileCollisionDialog.FileCollisionAction.OVERWRITE_IF_SIZE_DIFFERS,
                        "overwrite_if_size_differs" },
                { FileCollisionDialog.FileCollisionAction.RESUME, "resume" },
                { FileCollisionDialog.FileCollisionAction.RENAME, "rename" },
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: FileCollisionDialog.FileCollisionAction keys and localized action names");
        lines.add(sourceHeader("FileCollisionDialog.FileCollisionAction (locale=en)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: enum_name action_key action_name");
        lines.add("enum_name\taction_key\taction_name");
        for (Object[] c : cases) {
            FileCollisionDialog.FileCollisionAction action =
                    (FileCollisionDialog.FileCollisionAction) c[0];
            lines.add(String.join("\t",
                    action.name(),
                    (String) c[1],
                    field(action.getActionName())));
        }
        writeLines(out, lines);
    }

    private static String invokeJobStatus(com.mucommander.job.impl.FileJob job, AbstractFile file)
            throws Exception {
        Method nextFile = com.mucommander.job.impl.FileJob.class
                .getDeclaredMethod("nextFile", AbstractFile.class);
        nextFile.setAccessible(true);
        nextFile.invoke(job, file);
        return job.getStatusString();
    }

    private static void writeJobImplStatus(Path out) throws Exception {
        Path temp = Files.createTempDirectory("mc-job-impl-status-");
        try {
            AbstractFile dir = FileFactory.getFile(temp.toString());
            AbstractFile file = dir.getChild("file.txt");
            com.mucommander.commons.file.util.FileSet files =
                    new com.mucommander.commons.file.util.FileSet(dir, file);
            List<String> lines = new ArrayList<>();
            lines.add("# fixture: implementation job status strings");
            lines.add(sourceHeader(
                    "CopyJob/MoveJob/DeleteJob/MkdirJob.getStatusString (locale=en)"));
            lines.add("# regenerated_by: scripts/gen-fixtures.sh");
            lines.add("# columns: case_id status current_filename");
            lines.add("case_id\tstatus\tcurrent_filename");

            Method currentFilename = com.mucommander.job.impl.FileJob.class
                    .getDeclaredMethod("getCurrentFilename");
            currentFilename.setAccessible(true);

            List<Object[]> probes = new ArrayList<>();
            probes.add(new Object[] {
                    "copy",
                    new CopyJob(null, null, files, dir, null,
                            CopyJob.TransferMode.COPY,
                            FileCollisionDialog.FileCollisionAction.ASK) });
            probes.add(new Object[] {
                    "download",
                    new CopyJob(null, null, files, dir, null,
                            CopyJob.TransferMode.DOWNLOAD,
                            FileCollisionDialog.FileCollisionAction.ASK) });
            probes.add(new Object[] {
                    "move",
                    new MoveJob(null, null, files, dir, null,
                            FileCollisionDialog.FileCollisionAction.ASK, false) });
            probes.add(new Object[] {
                    "delete",
                    new DeleteJob(null, null, files, false) });
            probes.add(new Object[] {
                    "mkdir",
                    new MkdirJob(null, null, files) });

            for (Object[] p : probes) {
                String name = (String) p[0];
                com.mucommander.job.impl.FileJob job =
                        (com.mucommander.job.impl.FileJob) p[1];
                lines.add(String.join("\t",
                        name + "_initial",
                        field(job.getStatusString()),
                        field((String) currentFilename.invoke(job))));
                lines.add(String.join("\t",
                        name + "_after_file",
                        field(invokeJobStatus(job, file)),
                        field((String) currentFilename.invoke(job))));
            }

            // Статус проверки целостности CopyJob (isCheckingIntegrity=true).
            CopyJob verifyJob = new CopyJob(null, null, files, dir, null,
                    CopyJob.TransferMode.COPY,
                    FileCollisionDialog.FileCollisionAction.ASK);
            Field checking = com.mucommander.job.impl.TransferFileJob.class
                    .getDeclaredField("isCheckingIntegrity");
            checking.setAccessible(true);
            invokeJobStatus(verifyJob, file);
            checking.setBoolean(verifyJob, true);
            lines.add(String.join("\t",
                    "copy_verifying",
                    field(verifyJob.getStatusString()),
                    field((String) currentFilename.invoke(verifyJob))));

            writeLines(out, lines);
        } finally {
            deleteRecursively(temp);
        }
    }

    private static void writeJobActions(Path out) throws Exception {
        Object[][] cases = {
                { FileJobAction.SKIP, "skip" },
                { FileJobAction.SKIP_ALL, "skip_all" },
                { FileJobAction.RETRY, "retry" },
                { FileJobAction.CANCEL, "cancel" },
                { FileJobAction.APPEND, "resume" },
                { FileJobAction.OK, "ok" },
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: FileJobAction action keys and localized action names");
        lines.add(sourceHeader("FileJobAction.actionKey/getActionName (locale=en)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: enum_name action_key action_name");
        lines.add("enum_name\taction_key\taction_name");
        for (Object[] c : cases) {
            FileJobAction action = (FileJobAction) c[0];
            lines.add(String.join("\t",
                    action.name(),
                    (String) c[1],
                    field(action.getActionName())));
        }
        writeLines(out, lines);
    }

    private static void generateText(Path dir) throws Exception {
        // Инициализирует Translator до загрузки SizeFormat: его статические
        // поля берут строки словаря при инициализации класса.
        new TranslationServiceProvider();
        Files.createDirectories(dir);
        writeTextDuration(dir.resolve("duration.tsv"));
        writeTextSizeFormat(dir.resolve("size_format.tsv"));
        writeTextSizeUnits(dir.resolve("size_units.tsv"));
        writeTextDate(dir.resolve("date_format.tsv"));
        writeTextDateSeparator(dir.resolve("date_separator.tsv"));
    }

    private static void writeTextSizeFormat(Path out) throws Exception {
        Object[][] cases = {
                { "negative", -1L, SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_SHORT },
                { "zero_none", 0L, SizeFormat.DIGITS_SHORT },
                { "one_none", 1L, SizeFormat.DIGITS_SHORT },
                { "one_long", 1L, SizeFormat.DIGITS_SHORT | SizeFormat.UNIT_LONG },
                { "zero_long", 0L, SizeFormat.DIGITS_SHORT | SizeFormat.UNIT_LONG },
                { "two_long", 2L, SizeFormat.DIGITS_SHORT | SizeFormat.UNIT_LONG },
                { "two_short_space", 2L,
                        SizeFormat.DIGITS_SHORT | SizeFormat.UNIT_SHORT | SizeFormat.INCLUDE_SPACE },
                { "two_none_space", 2L,
                        SizeFormat.DIGITS_SHORT | SizeFormat.INCLUDE_SPACE },
                { "under_kb_full", 1023L,
                        SizeFormat.DIGITS_FULL | SizeFormat.UNIT_LONG },
                { "under_kb_medium", 1023L,
                        SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_SHORT },
                { "round_zero_short", 0L,
                        SizeFormat.DIGITS_SHORT | SizeFormat.ROUND_TO_KB | SizeFormat.UNIT_SHORT },
                { "round_zero_none", 0L,
                        SizeFormat.DIGITS_MEDIUM | SizeFormat.ROUND_TO_KB },
                { "round_one_full", 1L,
                        SizeFormat.DIGITS_FULL | SizeFormat.ROUND_TO_KB },
                { "round_1023_long", 1023L,
                        SizeFormat.DIGITS_MEDIUM | SizeFormat.ROUND_TO_KB | SizeFormat.UNIT_LONG
                                | SizeFormat.INCLUDE_SPACE },
                { "kb_exact_medium", 1024L, SizeFormat.DIGITS_MEDIUM },
                { "kb_exact_medium_short", 1024L,
                        SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_SHORT },
                { "kb_fraction_medium", 1536L,
                        SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_SHORT | SizeFormat.INCLUDE_SPACE },
                { "kb_near_ten_medium", 1024L * 10 - 1, SizeFormat.DIGITS_MEDIUM },
                { "kb_ten_medium", 1024L * 10, SizeFormat.DIGITS_MEDIUM },
                { "kb_nine_short", 1024L * 9 + 512,
                        SizeFormat.DIGITS_SHORT | SizeFormat.UNIT_SHORT },
                { "mb_436_medium", 1024L * 436,
                        SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_SHORT },
                { "mb_exact_medium", 1024L * 1024,
                        SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_SHORT },
                { "mb_fraction_medium_long", 4_509_715L,
                        SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_LONG | SizeFormat.INCLUDE_SPACE },
                { "mb_nine_short", 1024L * 1024 * 9,
                        SizeFormat.DIGITS_SHORT | SizeFormat.UNIT_LONG },
                { "mb_ten_medium", 1024L * 1024 * 10, SizeFormat.DIGITS_MEDIUM },
                { "gb_exact_medium", 1L << 30, SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_SHORT },
                { "gb_fraction_medium", (1L << 30) + (1L << 30) / 5,
                        SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_SHORT },
                { "gb_short", (1L << 30) + (1L << 29),
                        SizeFormat.DIGITS_SHORT | SizeFormat.UNIT_SHORT },
                { "gb_ten_medium", 10L * (1L << 30), SizeFormat.DIGITS_MEDIUM },
                { "tb_exact_medium", 1L << 40, SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_SHORT },
                { "tb_five_medium", 5L * (1L << 40),
                        SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_SHORT },
                { "tb_ten_medium", 10L * (1L << 40), SizeFormat.DIGITS_MEDIUM },
                { "full_1024_short", 1024L,
                        SizeFormat.DIGITS_FULL | SizeFormat.UNIT_SHORT },
                { "full_mb_long_space", 1024L * 1024,
                        SizeFormat.DIGITS_FULL | SizeFormat.UNIT_LONG | SizeFormat.INCLUDE_SPACE },
                { "full_long_max_none", Long.MAX_VALUE, SizeFormat.DIGITS_FULL },
                { "full_zero", 0L, SizeFormat.DIGITS_FULL | SizeFormat.UNIT_LONG },
                { "speed_no_unit", 1536L, SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_SPEED },
                { "speed_short_space", 1536L,
                        SizeFormat.DIGITS_MEDIUM | SizeFormat.UNIT_SHORT | SizeFormat.UNIT_SPEED
                                | SizeFormat.INCLUDE_SPACE },
                { "speed_round_kb", 512L,
                        SizeFormat.ROUND_TO_KB | SizeFormat.UNIT_SHORT | SizeFormat.UNIT_SPEED },
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: SizeFormat.format localized byte sizes");
        lines.add(sourceHeader("SizeFormat.format (locale=en, decimal '.', grouping ',')"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id size format output");
        lines.add("case_id\tsize\tformat\toutput");
        for (Object[] c : cases) {
            long size = (Long) c[1];
            int format = (Integer) c[2];
            lines.add(String.join("\t",
                    (String) c[0],
                    Long.toString(size),
                    Integer.toString(format),
                    field(SizeFormat.format(size, format))));
        }
        writeLines(out, lines);
    }

    private static void writeTextSizeUnits(Path out) throws Exception {
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: SizeFormat.getUnitString and SizeFormat.getUnitBytes");
        lines.add(sourceHeader("SizeFormat.getUnitString/getUnitBytes (locale=en)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id operation unit speed output");
        lines.add("case_id\toperation\tunit\tspeed\toutput");
        for (int unit = 0; unit <= 5; unit++) {
            for (int speed = 0; speed <= 1; speed++) {
                lines.add(String.join("\t",
                        "unit_string_" + unit + "_" + speed,
                        "unit_string",
                        Integer.toString(unit),
                        Integer.toString(speed),
                        field(SizeFormat.getUnitString(unit, speed == 1))));
            }
            lines.add(String.join("\t",
                    "unit_bytes_" + unit,
                    "unit_bytes",
                    Integer.toString(unit),
                    "-",
                    Long.toString(SizeFormat.getUnitBytes(unit))));
        }
        writeLines(out, lines);
    }

    private static void writeTextDate(Path out) throws Exception {
        String[][] configs = {
                { "default", "MM/dd/yy", "/", "hh:mm a" },
                { "iso24", "yyyy/MM/dd", "/", "HH:mm:ss" },
                { "dot_ddmm", "dd/MM/yyyy", ".", "HH:mm:ss" },
                { "dash_12h", "yyyy/MM/dd", "-", "hh:mm a" },
                { "month_year_day", "MM/yyyy/dd", "/", "hh:mm:ss a" },
                { "literal", "'Date:' yyyy-MM-dd", "/", "'at' HH:mm:ss" },
        };
        long[] dates = { 0L, 951_782_400_000L, 1_700_000_000_000L, 1_709_164_800_123L, -1L };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: CustomDateFormat date format from preferences (TZ=UTC)");
        lines.add(sourceHeader(
                "CustomDateFormat.getDateFormatString/replaceDateSeparator/format (locale=en, TZ=UTC)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id date_format date_separator time_format date_ms output");
        lines.add("case_id\tdate_format\tdate_separator\ttime_format\tdate_ms\toutput");
        for (String[] config : configs) {
            MuConfigurations.getPreferences().setVariable(MuPreference.DATE_FORMAT, config[1]);
            MuConfigurations.getPreferences().setVariable(MuPreference.DATE_SEPARATOR, config[2]);
            MuConfigurations.getPreferences().setVariable(MuPreference.TIME_FORMAT, config[3]);
            CustomDateFormat.updateDateFormat();
            for (int i = 0; i < dates.length; i++) {
                lines.add(String.join("\t",
                        config[0] + "_" + i,
                        field(config[1]),
                        field(config[2]),
                        field(config[3]),
                        Long.toString(dates[i]),
                        field(CustomDateFormat.format(new Date(dates[i])))));
            }
        }
        writeLines(out, lines);
    }

    private static void writeTextDateSeparator(Path out) throws Exception {
        String[][] cases = {
                { "slash_unchanged", "MM/dd/yy", "/" },
                { "dot", "MM/dd/yyyy", "." },
                { "dash", "a/b/c", "-" },
                { "no_slash", "abc", "." },
                { "empty_separator", "a/b", "" },
                { "null_separator", "a/b", null },
                { "multiple", "a//b/", ":" },
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: CustomDateFormat.replaceDateSeparator");
        lines.add(sourceHeader("CustomDateFormat.replaceDateSeparator"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id pattern separator output");
        lines.add("case_id\tpattern\tseparator\toutput");
        for (String[] c : cases) {
            String separator = c[2];
            lines.add(String.join("\t",
                    c[0],
                    field(c[1]),
                    separator == null ? "<null>" : field(separator),
                    field(CustomDateFormat.replaceDateSeparator(c[1], separator))));
        }
        writeLines(out, lines);
    }

    private static void writeTextDuration(Path out) throws Exception {
        long[][] cases = {
                { 0, 0 },
                { 1, 499 },
                { 2, 500 },
                { 3, 1_000 },
                { 4, 1_500 },
                { 5, 61_000 },
                { 6, 3_661_000 },
                { 7, 90_061_000 },
                { 8, (2_592_000L + 90_061L) * 1000L },
                { 9, (31_104_000L + 2_592_000L + 90_061L) * 1000L },
                { 10, 1001L * Integer.MAX_VALUE },
                { 11, -500 },
                { 12, -1_500 },
                { 13, 2_345 },
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: DurationFormat.format localized duration strings");
        lines.add(sourceHeader("DurationFormat.format (locale=en)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id duration_ms output");
        lines.add("case_id\tduration_ms\toutput");
        for (long[] c : cases) {
            lines.add(String.join("\t",
                    "duration_" + c[0],
                    Long.toString(c[1]),
                    field(DurationFormat.format(c[1]))));
        }
        writeLines(out, lines);
    }

    private static String collisionName(int collision) {
        return switch (collision) {
            case FileCollisionChecker.NO_COLLISION -> "NO_COLLISION";
            case FileCollisionChecker.DESTINATION_FILE_ALREADY_EXISTS -> "DESTINATION_FILE_ALREADY_EXISTS";
            case FileCollisionChecker.SAME_SOURCE_AND_DESTINATION -> "SAME_SOURCE_AND_DESTINATION";
            case FileCollisionChecker.SOURCE_PARENT_OF_DESTINATION -> "SOURCE_PARENT_OF_DESTINATION";
            default -> "UNKNOWN_" + collision;
        };
    }

    private static void writeJobCollisions(Path out) throws Exception {
        Path temp = Files.createTempDirectory("mc-job-collisions-");
        try {
            Files.createDirectories(temp.resolve("dir/sub"));
            Files.createDirectories(temp.resolve("other_dir"));
            Files.writeString(temp.resolve("dir/child.txt"), "x", StandardCharsets.UTF_8);
            Files.writeString(temp.resolve("dir/sub/nested.txt"), "y", StandardCharsets.UTF_8);
            Files.writeString(temp.resolve("other.txt"), "z", StandardCharsets.UTF_8);
            String[][] cases = {
                    { "no_collision_new_dest", "-", "missing.txt" },
                    { "dest_exists_file_null_source", "-", "other.txt" },
                    { "dest_exists_dir_null_source", "-", "other_dir" },
                    { "same_file", "dir/child.txt", "dir/child.txt" },
                    { "same_dir", "dir", "dir" },
                    { "parent_of_child", "dir", "dir/child.txt" },
                    { "parent_of_nested_dir", "dir", "dir/sub" },
                    { "parent_of_nested_file", "dir", "dir/sub/nested.txt" },
                    { "different_existing_file", "dir/child.txt", "other.txt" },
                    { "different_new_file", "dir/child.txt", "missing.txt" },
                    { "dest_existing_dir_not_collision", "dir/child.txt", "other_dir" },
                    { "source_parent_of_missing_child", "dir", "dir/new.txt" },
            };
            List<String> lines = new ArrayList<>();
            lines.add("# fixture: FileCollisionChecker.checkForCollision");
            lines.add(sourceHeader("FileCollisionChecker.checkForCollision on LocalFile tree"));
            lines.add("# regenerated_by: scripts/gen-fixtures.sh");
            lines.add("# columns: case_id source dest code name");
            lines.add("case_id\tsource\tdest\tcode\tname");
            for (String[] c : cases) {
                AbstractFile source = "-".equals(c[1]) ? null : FileFactory.getFile(temp.resolve(c[1]).toString());
                AbstractFile dest = FileFactory.getFile(temp.resolve(c[2]).toString());
                int collision = FileCollisionChecker.checkForCollision(source, dest);
                lines.add(String.join("\t",
                        c[0],
                        c[1],
                        c[2],
                        Integer.toString(collision),
                        collisionName(collision)));
            }
            writeLines(out, lines);
        } finally {
            deleteRecursively(temp);
        }
    }

    private static abstract class ProgressProbeJobBase extends com.mucommander.job.impl.FileJob {
        FileJobState probeState = FileJobState.RUNNING;
        String probeStatus = "";
        long probeEndDate = 2_000;
        long probeEffectiveTime = 1_000;
        float probeTotalPercent = 0.5f;
        long probePauseStart = 0;

        ProgressProbeJobBase() {
            super((com.mucommander.ui.dialog.file.ProgressDialog) null,
                    (com.mucommander.ui.main.MainFrame) null, new com.mucommander.commons.file.util.FileSet());
        }

        @Override public FileJobState getState() { return probeState; }
        @Override public String getStatusString() { return probeStatus; }
        @Override public long getEndDate() { return probeEndDate; }
        @Override public long getEffectiveJobTime() { return probeEffectiveTime; }
        @Override public float getTotalPercentDone() { return probeTotalPercent; }
        @Override public long getPauseStartDate() { return probePauseStart; }
        @Override protected boolean hasFolderChangedImpl(AbstractFile folder) { return false; }
        @Override protected boolean processFile(AbstractFile file, Object recurseParams) { return true; }
    }

    private static final class TransferProgressProbeJob extends com.mucommander.job.impl.TransferFileJob {
        FileJobState probeState = FileJobState.RUNNING;
        String probeStatus = "";
        long probeEndDate = 2_000;
        long probeEffectiveTime = 1_000;
        float probeTotalPercent = 0.5f;
        long probePauseStart = 0;
        long probeTotalBytes = 0;
        long probeSkippedBytes = 0;
        float probeFilePercent = 0.0f;
        long probeFileSize = -1;
        long probeFileBytes = 0;

        TransferProgressProbeJob() {
            super((com.mucommander.ui.dialog.file.ProgressDialog) null,
                    (com.mucommander.ui.main.MainFrame) null, new com.mucommander.commons.file.util.FileSet());
        }

        @Override public FileJobState getState() { return probeState; }
        @Override public String getStatusString() { return probeStatus; }
        @Override public long getEndDate() { return probeEndDate; }
        @Override public long getEffectiveJobTime() { return probeEffectiveTime; }
        @Override public float getTotalPercentDone() { return probeTotalPercent; }
        @Override public long getPauseStartDate() { return probePauseStart; }
        @Override public long getTotalByteCount() { return probeTotalBytes; }
        @Override public long getTotalSkippedByteCount() { return probeSkippedBytes; }
        @Override public float getFilePercentDone() { return probeFilePercent; }
        @Override public long getCurrentFileSize() { return probeFileSize; }
        @Override public long getCurrentFileByteCount() { return probeFileBytes; }
        @Override protected boolean hasFolderChangedImpl(AbstractFile folder) { return false; }
        @Override protected boolean processFile(AbstractFile file, Object recurseParams) { return true; }
    }

    private static final class ProgressInput {
        final String id;
        final boolean transfer;
        final boolean fullUpdate;
        final FileJobState state;
        final String status;
        final long endDate;
        final long effectiveTime;
        final long pauseStart;
        final float totalPercent;
        final long totalBytes;
        final long skippedBytes;
        final float filePercent;
        final long fileSize;
        final long fileBytes;
        final long lastTime;
        ProgressInput(String id, boolean transfer, boolean fullUpdate, FileJobState state,
                String status, long endDate, long effectiveTime, long pauseStart, float totalPercent,
                long totalBytes, long skippedBytes, float filePercent, long fileSize, long fileBytes,
                long lastTime) {
            this.id = id;
            this.transfer = transfer;
            this.fullUpdate = fullUpdate;
            this.state = state;
            this.status = status;
            this.endDate = endDate;
            this.effectiveTime = effectiveTime;
            this.pauseStart = pauseStart;
            this.totalPercent = totalPercent;
            this.totalBytes = totalBytes;
            this.skippedBytes = skippedBytes;
            this.filePercent = filePercent;
            this.fileSize = fileSize;
            this.fileBytes = fileBytes;
            this.lastTime = lastTime;
        }
    }

    private static void writeJobProgress(Path out) throws Exception {
        ProgressInput[] cases = {
                new ProgressInput("non_transfer_label_only", false, false, FileJobState.RUNNING,
                        "Doing work", 2000, 1000, 77, 0.5f, 0, 0, 0f, -1, 0, 2000),
                new ProgressInput("non_transfer_full", false, true, FileJobState.RUNNING,
                        "Doing work", 2000, 1000, 77, 0.5f, 0, 0, 0f, -1, 0, 2000),
                new ProgressInput("non_transfer_paused_full", false, true, FileJobState.PAUSED,
                        "Paused status", 2000, 1000, 33, 0.5f, 0, 0, 0f, -1, 0, 2000),
                new ProgressInput("non_transfer_zero_percent_full", false, true, FileJobState.RUNNING,
                        "Zero", 2000, 0, 0, 0.0f, 0, 0, 0f, -1, 0, 2000),
                new ProgressInput("non_transfer_finished_label", false, false, FileJobState.FINISHED,
                        "Ignored", 2000, 1000, 0, 1.0f, 0, 0, 0f, -1, 0, 2000),
                new ProgressInput("non_transfer_interrupted_label", false, false, FileJobState.INTERRUPTED,
                        "Ignored", 2000, 500, 0, 0.0f, 0, 0, 0f, -1, 0, 2000),
                new ProgressInput("transfer_full", true, true, FileJobState.RUNNING,
                        "Transferring", 2000, 1000, 0, 0.25f, 500, 100, 0.5f, 1000, 500, 1500),
                new ProgressInput("transfer_file_done", true, true, FileJobState.RUNNING,
                        "Done file", 2000, 1000, 0, 1.0f, 1000, 0, 1.0f, 1000, 1000, 2000),
                new ProgressInput("transfer_size_unknown", true, true, FileJobState.RUNNING,
                        "Unknown size", 2000, 1000, 0, 0.5f, 0, 0, 0.5f, -1, 0, 2000),
                new ProgressInput("transfer_zero_bps_infinite", true, true, FileJobState.RUNNING,
                        "Zero bps", 2000, 1000, 0, 0.5f, 0, 0, 0.5f, 1000, 0, 2000),
                new ProgressInput("transfer_zero_effective_time", true, true, FileJobState.RUNNING,
                        "Eff zero", 2000, 0, 0, 0.5f, 200, 0, 0.5f, 1000, 500, 2000),
                new ProgressInput("transfer_label_only", true, false, FileJobState.RUNNING,
                        "Label only", 2000, 1000, 0, 0.5f, 500, 0, 0.5f, 1000, 500, 1000),
                new ProgressInput("transfer_paused_full", true, true, FileJobState.PAUSED,
                        "Paused transfer", 2000, 1000, 55, 0.5f, 500, 100, 0.5f, 1000, 500, 1500),
                new ProgressInput("transfer_finished_label", true, false, FileJobState.FINISHED,
                        "Ignored", 2000, 1000, 0, 1.0f, 1000, 0, 1.0f, 1000, 1000, 2000),
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: JobProgress.calcJobProgress");
        lines.add(sourceHeader("JobProgress.calcJobProgress over FileJob/TransferFileJob probes (locale=en)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id transfer full_update state status end_date effective_time pause_start "
                + "total_percent total_bytes skipped_bytes file_percent file_size file_bytes last_time "
                + "ret job_status file_pct_int file_text bytes_total total_bps last_time_out current_bps "
                + "total_pct_int total_text effective_out pause_start_out");
        lines.add("case_id\ttransfer\tfull_update\tstate\tstatus\tend_date\teffective_time\tpause_start\t"
                + "total_percent\ttotal_bytes\tskipped_bytes\tfile_percent\tfile_size\tfile_bytes\tlast_time\t"
                + "ret\tjob_status\tfile_pct_int\tfile_text\tbytes_total\ttotal_bps\tlast_time_out\t"
                + "current_bps\ttotal_pct_int\ttotal_text\teffective_out\tpause_start_out");
        Field lastTimeField = JobProgress.class.getDeclaredField("lastTime");
        lastTimeField.setAccessible(true);
        for (ProgressInput c : cases) {
            JobProgress progress;
            boolean ret;
            String jobStatus;
            int filePct;
            String fileText;
            long bytesTotal;
            long totalBps;
            long lastTimeOut;
            long currentBps;
            int totalPct;
            String totalText;
            long effectiveOut;
            long pauseOut;
            if (!c.transfer) {
                ProgressProbeJobBase job = new ProgressProbeJobBase() {};
                job.probeState = c.state;
                job.probeStatus = c.status;
                job.probeEndDate = c.endDate;
                job.probeEffectiveTime = c.effectiveTime;
                job.probePauseStart = c.pauseStart;
                job.probeTotalPercent = c.totalPercent;
                progress = job.getJobProgress();
                lastTimeField.setLong(progress, c.lastTime);
                ret = progress.calcJobProgress(c.fullUpdate);
                jobStatus = progress.getJobStatusString();
                filePct = progress.getFilePercentInt();
                fileText = progress.getFileProgressText();
                bytesTotal = progress.getBytesTotal();
                totalBps = progress.getTotalBps();
                lastTimeOut = progress.getLastTime();
                currentBps = progress.getCurrentBps();
                totalPct = progress.getTotalPercentInt();
                totalText = progress.getTotalProgressText();
                effectiveOut = progress.getEffectiveJobTime();
                pauseOut = progress.getJobPauseStartDate();
            } else {
                TransferProgressProbeJob job = new TransferProgressProbeJob();
                job.probeState = c.state;
                job.probeStatus = c.status;
                job.probeEndDate = c.endDate;
                job.probeEffectiveTime = c.effectiveTime;
                job.probePauseStart = c.pauseStart;
                job.probeTotalPercent = c.totalPercent;
                job.probeTotalBytes = c.totalBytes;
                job.probeSkippedBytes = c.skippedBytes;
                job.probeFilePercent = c.filePercent;
                job.probeFileSize = c.fileSize;
                job.probeFileBytes = c.fileBytes;
                progress = job.getJobProgress();
                lastTimeField.setLong(progress, c.lastTime);
                ret = progress.calcJobProgress(c.fullUpdate);
                jobStatus = progress.getJobStatusString();
                filePct = progress.getFilePercentInt();
                fileText = progress.getFileProgressText();
                bytesTotal = progress.getBytesTotal();
                totalBps = progress.getTotalBps();
                lastTimeOut = progress.getLastTime();
                currentBps = progress.getCurrentBps();
                totalPct = progress.getTotalPercentInt();
                totalText = progress.getTotalProgressText();
                effectiveOut = progress.getEffectiveJobTime();
                pauseOut = progress.getJobPauseStartDate();
            }
            lines.add(String.join("\t",
                    c.id,
                    Boolean.toString(c.transfer),
                    Boolean.toString(c.fullUpdate),
                    c.state.name().toLowerCase(Locale.ROOT),
                    field(c.status),
                    Long.toString(c.endDate),
                    Long.toString(c.effectiveTime),
                    Long.toString(c.pauseStart),
                    Float.toString(c.totalPercent),
                    Long.toString(c.totalBytes),
                    Long.toString(c.skippedBytes),
                    Float.toString(c.filePercent),
                    Long.toString(c.fileSize),
                    Long.toString(c.fileBytes),
                    Long.toString(c.lastTime),
                    Boolean.toString(ret),
                    field(jobStatus),
                    Integer.toString(filePct),
                    field(fileText),
                    Long.toString(bytesTotal),
                    Long.toString(totalBps),
                    Long.toString(lastTimeOut),
                    Long.toString(currentBps),
                    Integer.toString(totalPct),
                    field(totalText),
                    Long.toString(effectiveOut),
                    Long.toString(pauseOut)));
        }
        writeLines(out, lines);
    }

    private static final class StatusProbeJob extends com.mucommander.job.impl.FileJob {
        StatusProbeJob() {
            super((com.mucommander.ui.dialog.file.ProgressDialog) null,
                    (com.mucommander.ui.main.MainFrame) null, new com.mucommander.commons.file.util.FileSet());
        }
        void moveTo(AbstractFile file) { nextFile(file); }
        @Override protected boolean hasFolderChangedImpl(AbstractFile folder) { return false; }
        @Override protected boolean processFile(AbstractFile file, Object recurseParams) { return true; }
    }

    private static void writeJobStatus(Path out) throws Exception {
        Path temp = Files.createTempDirectory("mc-job-status-");
        try {
            Path file = temp.resolve("file.txt");
            Files.writeString(file, "x", StandardCharsets.UTF_8);
            StatusProbeJob job = new StatusProbeJob();
            List<String> lines = new ArrayList<>();
            lines.add("# fixture: FileJob.getStatusString default implementation");
            lines.add(sourceHeader("com.mucommander.job.impl.FileJob.getStatusString/nextFile (locale=en)"));
            lines.add("# regenerated_by: scripts/gen-fixtures.sh");
            lines.add("# columns: case_id status current_filename");
            lines.add("case_id\tstatus\tcurrent_filename");
            lines.add(String.join("\t", "initial", field(job.getStatusString()), "<empty>"));
            AbstractFile handle = FileFactory.getFile(file.toString());
            job.moveTo(handle);
            lines.add(String.join("\t",
                    "after_next_file",
                    field(job.getStatusString()),
                    field("'" + handle.getName() + "'")));
            writeLines(out, lines);
        } finally {
            deleteRecursively(temp);
        }
    }

    // ------------------------------------------------------------ os-linux

    private static void generateOsLinux(Path dir) throws Exception {
        Files.createDirectories(dir);
        List<String[]> cases = readTsv(dir.resolve("cases.tsv"));
        List<String> detection = new ArrayList<>();
        detection.add("# fixture: Linux desktop adapter detection (os-linux)");
        detection.add(sourceHeader("LinuxOperatingSystemServiceProvider.getDesktopAdapters isAvailable"));
        detection.add("# regenerated_by: scripts/gen-fixtures.sh");
        detection.add("# input: os-linux/cases.tsv (env/scripts); child JVM per case with clean PATH");
        detection.add("# columns: case_id adapter available");
        detection.add("case_id\tadapter\tavailable");
        List<String> commands = new ArrayList<>();
        commands.add("# fixture: commands and associations registered by Linux desktop adapter init");
        commands.add(sourceHeader("Gnome/Kde/Xfce DesktopAdapter.init + CommandManager"));
        commands.add("# regenerated_by: scripts/gen-fixtures.sh");
        commands.add("# columns: case_id alias command display type");
        commands.add("case_id\talias\tcommand\tdisplay\ttype");
        List<String> summaryRows = new ArrayList<>();
        summaryRows.add("# fixture: winner, multi-click interval and file->command resolution");
        summaryRows.add(sourceHeader("DesktopManager adapter priority + getMultiClickInterval + getCommandForFile"));
        summaryRows.add("# regenerated_by: scripts/gen-fixtures.sh");
        summaryRows.add("# columns: case_id winner multiclick file_script file_doc");
        summaryRows.add("case_id\twinner\tmulticlick\tfile_script\tfile_doc");

        Path root = Files.createTempDirectory("mc-os-linux-cases-");
        try {
            for (String[] row : cases) {
                String caseId = row[0];
                Path bin = root.resolve("bin-" + caseId);
                Files.createDirectories(bin);
                List<String> env = parsePairs(row[1], ";");
                List<String> scripts = parsePairs(row[2], ";");
                Map<String, String> scriptMap = new java.util.LinkedHashMap<>();
                for (String script : scripts) {
                    int eq = script.indexOf('=');
                    String name = eq >= 0 ? script.substring(0, eq) : script;
                    String output = eq >= 0 ? script.substring(eq + 1) : null;
                    scriptMap.put(name, output);
                    Path file = bin.resolve(name);
                    String scriptBody = output == null
                            ? "#!/bin/sh\nexit 0\n"
                            : "#!/bin/sh\nprintf '%s' '" + output.replace("'", "'\\''") + "'\n";
                    Files.writeString(file, scriptBody, StandardCharsets.UTF_8);
                    file.toFile().setExecutable(true);
                }
                Path home = root.resolve("home-" + caseId);
                Files.createDirectories(home);
                ProcessBuilder pb = childProcessBuilder(dir, "oslinux-probe");
                Map<String, String> environment = pb.environment();
                for (String key : List.of("DESKTOP_SESSION", "XDG_CURRENT_DESKTOP",
                        "GNOME_DESKTOP_SESSION_ID", "KDE_FULL_SESSION", "KDE_SESSION_VERSION",
                        "XDG_DATA_HOME", "HOME", "PATH")) {
                    environment.remove(key);
                }
                environment.put("HOME", home.toString());
                environment.put("PATH", bin.toString());
                for (String pair : env) {
                    int eq = pair.indexOf('=');
                    if (eq > 0) {
                        environment.put(pair.substring(0, eq), pair.substring(eq + 1));
                    }
                }
                String output = runChild(pb, dir);
                String winner = "-";
                String multiclick = "-";
                String fileScript = "-";
                String fileDoc = "-";
                for (String line : output.split("\n")) {
                    if (line.isEmpty()) {
                        continue;
                    }
                    String[] cols = line.split("\t", -1);
                    switch (cols[0]) {
                        case "AVAIL" -> detection.add(String.join("\t", caseId, field(cols[1]), cols[2]));
                        case "WINNER" -> winner = cols[1];
                        case "COMMAND" -> commands.add(String.join("\t",
                                caseId, field(cols[1]), field(cols[2]), field(cols[3]), cols[4]));
                        case "MULTICLICK" -> multiclick = cols[1];
                        case "FILE" -> {
                            if ("script".equals(cols[1])) {
                                fileScript = cols[2];
                            } else if ("doc.txt".equals(cols[1])) {
                                fileDoc = cols[2];
                            }
                        }
                        default -> {
                            // Логи дочерней JVM (OsFamily и т.п.) пропускаем.
                        }
                    }
                }
                summaryRows.add(String.join("\t", caseId,
                        winner.equals("-") ? "-" : field(winner),
                        multiclick, field(fileScript), field(fileDoc)));
            }
        } finally {
            deleteRecursively(root);
        }
        writeLines(dir.resolve("detection.tsv"), detection);
        writeLines(dir.resolve("commands.tsv"), commands);
        writeLines(dir.resolve("summary.tsv"), summaryRows);
        writeOsLinuxTrash(dir);
    }

    private static List<String> parsePairs(String value, String separator) {
        if (value.equals("-") || value.isEmpty()) {
            return List.of();
        }
        return Arrays.asList(value.split(java.util.regex.Pattern.quote(separator), -1));
    }

    private static ProcessBuilder childProcessBuilder(Path fixtures, String mode) {
        String java = Paths.get(System.getProperty("java.home"), "bin", "java").toString();
        ProcessBuilder pb = new ProcessBuilder(
                java,
                "-Djava.awt.headless=true",
                "-Duser.timezone=UTC",
                "-Dfixture.commit=" + System.getProperty("fixture.commit", "unknown"),
                "-cp", System.getProperty("java.class.path"),
                "Fixtures", fixtures.toString(), mode);
        pb.redirectErrorStream(true);
        return pb;
    }

    private static String runChild(ProcessBuilder pb, Path dir) throws Exception {
        Process process = pb.start();
        String output = new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
        int code = process.waitFor();
        if (code != 0) {
            throw new IllegalStateException("child exited with " + code + ": " + output);
        }
        return output;
    }

    @SuppressWarnings("unchecked")
    private static void osLinuxProbe() throws Exception {
        Class<?> providerClass = Class.forName("com.mucommander.desktop.linux.LinuxOperatingSystemServiceProvider");
        Object provider = providerClass.getDeclaredConstructor().newInstance();
        java.lang.reflect.Method getAdapters = providerClass.getMethod("getDesktopAdapters");
        List<Object> adapters = (List<Object>) getAdapters.invoke(provider);
        List<Object> available = new ArrayList<>();
        for (Object adapter : adapters) {
            java.lang.reflect.Method isAvailable = adapter.getClass().getMethod("isAvailable");
            boolean flag = (Boolean) isAvailable.invoke(adapter);
            System.out.println("AVAIL\t" + adapter + "\t" + (flag ? "1" : "0"));
        }
        Object winner = null;
        for (int i = adapters.size() - 1; i >= 0; i--) {
            Object adapter = adapters.get(i);
            if ((Boolean) adapter.getClass().getMethod("isAvailable").invoke(adapter)) {
                winner = adapter;
                break;
            }
        }
        if (winner == null) {
            System.out.println("WINNER\t-");
            return;
        }
        System.out.println("WINNER\t" + winner);
        java.lang.reflect.Method init = winner.getClass().getMethod("init", boolean.class);
        init.invoke(winner, false);
        int interval = (Integer) winner.getClass().getMethod("getMultiClickInterval").invoke(winner);
        System.out.println("MULTICLICK\t" + interval);
        for (Command command : CommandManager.commands()) {
            System.out.println("COMMAND\t" + command.getAlias() + "\t" + command.getCommand()
                    + "\t" + command.getDisplayName() + "\t" + command.getType().name());
        }
        for (String name : List.of("script", "doc.txt")) {
            AbstractFile file = FileFactory.getFile("/tmp/mc-os-fixture/" + name);
            Command command = CommandManager.getCommandForFile(file, false);
            System.out.println("FILE\t" + name + "\t" + (command == null ? "-" : command.getAlias()));
        }
    }

    private static void osLinuxTrashProbe() throws Exception {
        Path home = Paths.get(System.getProperty("user.home"));
        Path work = Paths.get(System.getProperty("mc.os.work"));
        Files.createDirectories(work.resolve("one"));
        Files.createDirectories(work.resolve("two"));
        Files.createDirectories(work.resolve("folder"));
        Files.writeString(work.resolve("one/report.txt"), "first", StandardCharsets.UTF_8);
        Files.writeString(work.resolve("two/report.txt"), "second", StandardCharsets.UTF_8);
        Files.writeString(work.resolve("README"), "readme", StandardCharsets.UTF_8);
        Files.writeString(work.resolve("folder/inside.txt"), "inside", StandardCharsets.UTF_8);

        Class<?> trashClass = Class.forName("com.mucommander.desktop.linux.gnome.GnomeTrash");
        Object trash = trashClass.getDeclaredConstructor().newInstance();
        java.lang.reflect.Method canMove = trashClass.getMethod("canMoveToTrash", AbstractFile.class);
        java.lang.reflect.Method move = trashClass.getMethod("moveToTrash", AbstractFile.class, Runnable.class);
        java.lang.reflect.Method wait = trashClass.getMethod("waitForPendingOperations");
        java.lang.reflect.Method itemCount = trashClass.getMethod("getItemCount");
        java.lang.reflect.Method canEmpty = trashClass.getMethod("canEmpty");
        java.lang.reflect.Method canOpen = trashClass.getMethod("canOpen");
        java.lang.reflect.Method isTrashFile = trashClass.getMethod("isTrashFile", AbstractFile.class);

        List<String> rels = List.of("one/report.txt", "two/report.txt", "README", "folder");
        for (String rel : rels) {
            AbstractFile file = FileFactory.getFile(work.resolve(rel).toString(), true);
            boolean movable = (Boolean) canMove.invoke(trash, file);
            if (rel.equals("README")) {
                System.out.println("ROW\tcan_move\tlocal\t" + (movable ? "1" : "0"));
            }
            move.invoke(trash, file, (Runnable) () -> {});
        }
        wait.invoke(trash);

        Path trashRoot = home.resolve(".local/share/Trash");
        List<String> fileNames = new ArrayList<>();
        try (var stream = Files.list(trashRoot.resolve("files"))) {
            stream.forEach(path -> fileNames.add(path.getFileName().toString()));
        }
        fileNames.sort(Comparator.naturalOrder());
        System.out.println("ROW\tfiles\tall\t" + escapeField(String.join("|", fileNames)));
        Path infoDir = trashRoot.resolve("info");
        List<String> infoNames = new ArrayList<>();
        try (var stream = Files.list(infoDir)) {
            stream.forEach(path -> infoNames.add(path.getFileName().toString()));
        }
        infoNames.sort(Comparator.naturalOrder());
        boolean dateOk = true;
        for (String infoName : infoNames) {
            String content = Files.readString(infoDir.resolve(infoName), StandardCharsets.UTF_8);
            String normalized = content.replace(work.toString(), "<WORK>")
                    .replace(home.toString(), "<HOME>");
            StringBuilder rebuilt = new StringBuilder();
            for (String part : normalized.split("\n", -1)) {
                if (part.startsWith("DeletionDate=")) {
                    String date = part.substring("DeletionDate=".length());
                    if (!date.matches("\\d{4}-\\d{2}-\\d{2}T\\d{2}:\\d{2}:\\d{2}")) {
                        dateOk = false;
                        rebuilt.append(part);
                    } else {
                        rebuilt.append("DeletionDate=<DATE>");
                    }
                } else {
                    rebuilt.append(part);
                }
                if (rebuilt.length() > 0) {
                    // разделители восстановлены ниже
                }
            }
            // Разбиение и склейка по \n сохраняет табы внутри строк.
            StringBuilder joined = new StringBuilder();
            String[] parts = normalized.split("\n", -1);
            for (int i = 0; i < parts.length; i++) {
                String part = parts[i];
                if (part.startsWith("DeletionDate=")) {
                    String date = part.substring("DeletionDate=".length());
                    if (!date.matches("\\d{4}-\\d{2}-\\d{2}T\\d{2}:\\d{2}:\\d{2}")) {
                        dateOk = false;
                        joined.append(part);
                    } else {
                        joined.append("DeletionDate=<DATE>");
                    }
                } else {
                    joined.append(part);
                }
                if (i + 1 < parts.length) {
                    joined.append('\n');
                }
            }
            System.out.println("ROW\tinfo\t" + infoName + "\t" + escapeField(joined.toString()));
        }
        System.out.println("ROW\tdate_ok\t-\t" + (dateOk ? "1" : "0"));
        System.out.println("ROW\titem_count\t-\t" + itemCount.invoke(trash));
        System.out.println("ROW\tcan_empty\t-\t" + ((Boolean) canEmpty.invoke(trash) ? "1" : "0"));
        System.out.println("ROW\tcan_open\t-\t" + ((Boolean) canOpen.invoke(trash) ? "1" : "0"));
        AbstractFile original = FileFactory.getFile(work.resolve("one/report.txt").toString());
        AbstractFile moved = FileFactory.getFile(trashRoot.resolve("files/report.txt").toString());
        AbstractFile trashFolder = FileFactory.getFile(trashRoot.toString());
        System.out.println("ROW\tis_trash\toriginal\t" + ((Boolean) isTrashFile.invoke(trash, original) ? "1" : "0"));
        System.out.println("ROW\tis_trash\tmoved\t" + ((Boolean) isTrashFile.invoke(trash, moved) ? "1" : "0"));
        System.out.println("ROW\tis_trash\ttrash_folder\t" + ((Boolean) isTrashFile.invoke(trash, trashFolder) ? "1" : "0"));
    }

    private static void writeOsLinuxTrash(Path dir) throws Exception {
        Path home = Files.createTempDirectory("mc-os-linux-trash-home-");
        Path workRoot = home.resolve("work");
        try {
            String java = Paths.get(System.getProperty("java.home"), "bin", "java").toString();
            List<String> command = List.of(
                    java,
                    "-Djava.awt.headless=true",
                    "-Duser.timezone=UTC",
                    "-Duser.home=" + home,
                    "-Dmc.os.work=" + workRoot,
                    "-Dfixture.commit=" + System.getProperty("fixture.commit", "unknown"),
                    "-cp", System.getProperty("java.class.path"),
                    "Fixtures", dir.toString(), "oslinux-trash");
            ProcessBuilder pb = new ProcessBuilder(command);
            pb.redirectErrorStream(true);
            pb.environment().remove("XDG_DATA_HOME");
            pb.environment().put("PATH", "");
            String output = runChild(pb, dir);
            List<String> lines = new ArrayList<>();
            lines.add("# fixture: freedesktop trash move/collisions/.trashinfo (GnomeTrash)");
            lines.add(sourceHeader("GnomeTrash.moveToTrash/getItemCount/isTrashFile/canMoveToTrash"));
            lines.add("# regenerated_by: scripts/gen-fixtures.sh");
            lines.add("# columns: key name value");
            lines.add("key\tname\tvalue");
            for (String line : output.split("\n")) {
                if (line.startsWith("ROW\t")) {
                    lines.add(line.substring(4));
                }
            }
            writeLines(dir.resolve("trash.tsv"), lines);
        } finally {
            deleteRecursively(home);
        }
    }

    private static void writeLines(Path file, List<String> lines) throws Exception {
        Path parent = file.getParent();
        if (parent != null) {
            Files.createDirectories(parent);
        }
        Files.writeString(file, String.join("\n", lines) + "\n", StandardCharsets.UTF_8);
    }

    // -------------------------------------------------------------- os-macos

    private static void generateOsMacos(Path dir) throws Exception {
        if (!System.getProperty("os.name", "").startsWith("Mac")) {
            throw new IllegalStateException("os-macos fixtures require a macOS host (Java os-macos checks OsFamily)");
        }
        Files.createDirectories(dir);
        writeOsMacosAdapter(dir);
        writeOsMacosOpenWith(dir);
        writeOsMacosTrash(dir);
        writeOsMacosComments(dir);
    }

    private static String osMacosArg(String[] args, int index) {
        if (args.length <= index) {
            throw new IllegalArgumentException("os-macos mode requires argument #" + index);
        }
        return args[index];
    }

    private static ProcessBuilder osMacosChildBuilder(Path fixtures, String home, String mode, String... extra) {
        String java = Paths.get(System.getProperty("java.home"), "bin", "java").toString();
        List<String> command = new ArrayList<>();
        command.add(java);
        command.add("-Djava.awt.headless=true");
        command.add("-Duser.timezone=UTC");
        command.add("-Duser.home=" + home);
        command.add("-Dfixture.commit=" + System.getProperty("fixture.commit", "unknown"));
        command.add("-cp");
        command.add(System.getProperty("java.class.path"));
        command.add("Fixtures");
        command.add(fixtures.toString());
        command.add(mode);
        command.addAll(Arrays.asList(extra));
        ProcessBuilder pb = new ProcessBuilder(command);
        pb.redirectErrorStream(true);
        return pb;
    }

    private static String shellQuote(String value) {
        return "'" + value.replace("'", "'\\''") + "'";
    }

    private static String unescapeFixtureField(String value) {
        StringBuilder out = new StringBuilder(value.length());
        for (int i = 0; i < value.length(); i++) {
            char ch = value.charAt(i);
            if (ch == '\\' && i + 1 < value.length()) {
                char next = value.charAt(++i);
                switch (next) {
                    case 'n' -> out.append('\n');
                    case 't' -> out.append('\t');
                    case 'r' -> out.append('\r');
                    case '\\' -> out.append('\\');
                    default -> out.append('\\').append(next);
                }
            } else {
                out.append(ch);
            }
        }
        return out.toString();
    }

    private static String hex(byte[] bytes) {
        StringBuilder out = new StringBuilder(bytes.length * 2);
        for (byte b : bytes) {
            out.append(String.format("%02x", b));
        }
        return out.toString();
    }

    private static void setExecutable(Path file) throws Exception {
        file.toFile().setExecutable(true);
    }

    private static void writeFakeDscl(Path bin, String output) throws Exception {
        String body = "#!/bin/sh\nprintf '%s' " + shellQuote(output) + "\n";
        Path file = bin.resolve("dscl");
        Files.writeString(file, body, StandardCharsets.UTF_8);
        setExecutable(file);
    }

    private static void writeFakeDsclShell(Path bin, Path userShell) throws Exception {
        writeFakeDscl(bin, "UserShell: " + userShell + "\n");
    }

    private static void writeOsMacosAdapter(Path dir) throws Exception {
        List<String[]> cases = readTsv(dir.resolve("cases.tsv"));
        List<String> adapterRows = new ArrayList<>();
        adapterRows.add("# fixture: macOS desktop adapter (OSXDesktopAdapter)");
        adapterRows.add(sourceHeader("OSXDesktopAdapter isAvailable/getDefaultShell/getMultiClickInterval/init"));
        adapterRows.add("# regenerated_by: scripts/gen-fixtures.sh");
        adapterRows.add("# host: macOS");
        adapterRows.add("# input: os-macos/cases.tsv (dscl output/exit per case; child JVM with fake PATH)");
        adapterRows.add("# columns: case_id key name value");
        adapterRows.add("case_id\tkey\tname\tvalue");
        List<String> commandRows = new ArrayList<>();
        commandRows.add("# fixture: commands registered by macOS desktop adapter init");
        commandRows.add(sourceHeader("OSXDesktopAdapter.init + CommandManager"));
        commandRows.add("# regenerated_by: scripts/gen-fixtures.sh");
        commandRows.add("# columns: case_id alias command display type");
        commandRows.add("case_id\talias\tcommand\tdisplay\ttype");
        Path root = Files.createTempDirectory("mc-os-macos-adapter-");
        try {
            for (String[] row : cases) {
                String caseId = row[0];
                String dsclOutput = row[1];
                String dsclExit = row[2];
                Path bin = root.resolve("bin-" + caseId);
                Files.createDirectories(bin);
                if (!dsclOutput.equals("-")) {
                    String body = unescapeFixtureField(dsclOutput);
                    int exit = Integer.parseInt(dsclExit);
                    String script = "#!/bin/sh\nprintf '%s' " + shellQuote(body) + "\n"
                            + "if [ " + exit + " -ne 0 ]; then printf 'DS Error' >&2; fi\n"
                            + "exit " + exit + "\n";
                    Path dscl = bin.resolve("dscl");
                    Files.writeString(dscl, script, StandardCharsets.UTF_8);
                    setExecutable(dscl);
                }
                Path home = root.resolve("home-" + caseId);
                Files.createDirectories(home);
                ProcessBuilder pb = osMacosChildBuilder(dir, home.toString(), "osmacos-adapter");
                pb.environment().remove("HOME");
                pb.environment().remove("PATH");
                pb.environment().put("HOME", home.toString());
                pb.environment().put("PATH", bin.toString());
                String output = runChild(pb, dir);
                for (String line : output.split("\n")) {
                    if (!line.startsWith("ROW\t")) {
                        continue;
                    }
                    String[] cols = line.split("\t", -1);
                    switch (cols[1]) {
                        case "name", "available", "shell", "multiclick" ->
                                adapterRows.add(String.join("\t", caseId, cols[1], "-", escapeField(cols[2])));
                        case "command" -> commandRows.add(String.join("\t", caseId,
                                escapeField(cols[2]), escapeField(cols[3]), escapeField(cols[4]), cols[5]));
                        default -> {
                        }
                    }
                }
            }
        } finally {
            deleteRecursively(root);
        }
        writeLines(dir.resolve("adapter.tsv"), adapterRows);
        writeLines(dir.resolve("commands.tsv"), commandRows);
    }

    private static void osMacosAdapterProbe() throws Exception {
        OSXDesktopAdapter adapter = new OSXDesktopAdapter();
        System.out.println("ROW\tname\t" + adapter);
        System.out.println("ROW\tavailable\t" + (adapter.isAvailable() ? "1" : "0"));
        System.out.println("ROW\tshell\t" + adapter.getDefaultShell());
        System.out.println("ROW\tmulticlick\t" + adapter.getMultiClickInterval());
        try {
            adapter.init(false);
        } catch (Throwable t) {
            // HeadlessException из EAWTHandler — команды уже зарегистрированы.
        }
        List<Command> commands = new ArrayList<>(CommandManager.commands());
        commands.sort(Comparator.comparing(Command::getAlias));
        for (Command command : commands) {
            System.out.println("ROW\tcommand\t" + command.getAlias() + "\t" + command.getCommand()
                    + "\t" + command.getDisplayName() + "\t" + command.getType().name());
        }
    }

    private static void writeOsMacosOpenWith(Path dir) throws Exception {
        List<String> rows = new ArrayList<>();
        rows.add("# fixture: macOS Open With via duti/mdfind (OSXDesktopAdapter)");
        rows.add(sourceHeader("OSXDesktopAdapter isOpenWithAppsAvailable/getUtiForExtension/getAppsForOpenWith"));
        rows.add("# regenerated_by: scripts/gen-fixtures.sh");
        rows.add("# host: macOS");
        rows.add("# input: scenarios hardcoded in Fixtures.java (fake dscl/user-shell/duti/mdfind on PATH)");
        rows.add("# columns: case_id key name value");
        rows.add("case_id\tkey\tname\tvalue");
        Path root = Files.createTempDirectory("mc-os-macos-openwith-");
        try {
            for (String caseId : List.of("duti_missing", "duti_bad_help", "duti_normal")) {
                Path bin = root.resolve("bin-" + caseId);
                Files.createDirectories(bin);
                Path home = root.resolve("home-" + caseId);
                Files.createDirectories(home);
                Path userShell = bin.resolve("user-shell");
                writeFakeDsclShell(bin, userShell);
                Path duti = bin.resolve("duti");
                Files.writeString(userShell,
                        caseId.equals("duti_missing")
                                ? "#!/bin/sh\nexit 0\n"
                                : "#!/bin/sh\nprintf '%s\\n' " + shellQuote(duti.toString()) + "\n",
                        StandardCharsets.UTF_8);
                setExecutable(userShell);
                if (!caseId.equals("duti_missing")) {
                    String helpBody = caseId.equals("duti_normal")
                            ? "echo 'usage: duti [options] bundle_id' >&2; exit 1"
                            : "echo 'usage without key' >&2; exit 1";
                    String listBody = caseId.equals("duti_normal")
                            ? "case \"$2\" in public.plain-text) printf 'com.apple.TextEdit\\ncom.microsoft.VSCode\\ncom.example.with space\\ncom.example.Zed\\ncom.unknown.notes\\n'; exit 0;; *) exit 1;; esac"
                            : "exit 1";
                    String dutiScript = "#!/bin/sh\ncase \"$1\" in\n"
                            + "  -h) " + helpBody + ";;\n"
                            + "  -e) case \"$2\" in txt) echo 'UTTypeIdentifier = public.plain-text'; exit 0;; xyz) echo 'UTTypeIdentifier = '; exit 0;; *) exit 1;; esac;;\n"
                            + "  -l) " + listBody + ";;\n"
                            + "  *) exit 1;;\nesac\n";
                    Files.writeString(duti, dutiScript, StandardCharsets.UTF_8);
                    setExecutable(duti);
                    String mdfindScript = "#!/bin/sh\ncase \"$3\" in\n"
                            + "  com.apple.TextEdit) echo '/System/Applications/TextEdit.app';;\n"
                            + "  com.microsoft.VSCode) echo '/Applications/Visual Studio Code.app';;\n"
                            + "  com.example.Zed) echo '/Applications/Zed.app';;\n"
                            + "esac\nexit 0\n";
                    Path mdfind = bin.resolve("mdfind");
                    Files.writeString(mdfind, mdfindScript, StandardCharsets.UTF_8);
                    setExecutable(mdfind);
                }
                ProcessBuilder pb = osMacosChildBuilder(dir, home.toString(), "osmacos-openwith", caseId);
                pb.environment().remove("HOME");
                pb.environment().remove("PATH");
                pb.environment().put("HOME", home.toString());
                pb.environment().put("PATH", bin.toString());
                String output = runChild(pb, dir);
                for (String line : output.split("\n")) {
                    if (!line.startsWith("ROW\t")) {
                        continue;
                    }
                    String[] cols = line.split("\t", -1);
                    rows.add(String.join("\t", caseId, cols[1], cols[2], cols[3]));
                }
            }
        } finally {
            deleteRecursively(root);
        }
        writeLines(dir.resolve("open_with.tsv"), rows);
    }

    private static void osMacosOpenWithProbe(String caseId) throws Exception {
        FileIcons.setSystemIconsPolicy(SystemIconsPolicy.NEVER);
        OSXDesktopAdapter adapter = new OSXDesktopAdapter();
        System.out.println("ROW\tcan_enable\t-\t" + (adapter.canEnableOpenWithApps() ? "1" : "0"));
        System.out.println("ROW\tavailable\t-\t" + (adapter.isOpenWithAppsAvailable() ? "1" : "0"));
        Method utiMethod = OSXDesktopAdapter.class.getDeclaredMethod("getUtiForExtension", String.class);
        utiMethod.setAccessible(true);
        Object[][] utiCases = {
                {"txt", "txt"}, {"TXT", "TXT"}, {"xyz", "xyz"}, {"(null)", null}, {"(empty)", ""}};
        for (Object[] item : utiCases) {
            Object value = utiMethod.invoke(adapter, item[1]);
            System.out.println("ROW\tuti\t" + item[0] + "\t" + value);
        }
        AbstractFile file = FileFactory.getFile("/tmp/doc.txt");
        List<Command> commands = adapter.getAppsForOpenWith(file);
        System.out.println("ROW\tapps_count\t-\t" + commands.size());
        for (int i = 0; i < commands.size(); i++) {
            Command command = commands.get(i);
            String value = command.getDisplayName() + "|" + command.getAlias() + "|"
                    + command.getCommand() + "|" + command.getType().name();
            System.out.println("ROW\tapp\t" + (i + 1) + "\t" + value);
        }
    }

    private static void writeFakeOsascript(Path bin) throws Exception {
        String script = "#!/bin/sh\n"
                // `$(...)` срезает хвостовые переводы строк: добавляем маркер x.
                + "script=$(/bin/cat; printf x)\n"
                + "script=${script%x}\n"
                + "{ printf 'ARGS\\t%s\\n' \"$*\"; printf 'SCRIPT_BEGIN\\n%s\\nSCRIPT_END\\n' \"$script\"; } >> \"$OS_FAKE_LOG\"\n"
                + "case \"$script\" in\n"
                + "  *\"count of items in trash\"*) /bin/cat \"$OS_FAKE_CTL/count_out\"; exit \"$(/bin/cat \"$OS_FAKE_CTL/count_exit\")\" ;;\n"
                + "  *\"empty trash\"*) exit \"$(/bin/cat \"$OS_FAKE_CTL/empty_exit\")\" ;;\n"
                + "  *\"open trash\"*) exit \"$(/bin/cat \"$OS_FAKE_CTL/open_exit\")\" ;;\n"
                + "  *\"to the trash\"*) exit \"$(/bin/cat \"$OS_FAKE_CTL/move_exit\")\" ;;\n"
                + "  *) /bin/cat \"$OS_FAKE_CTL/default_out\"; exit \"$(/bin/cat \"$OS_FAKE_CTL/default_exit\")\" ;;\n"
                + "esac\n";
        Path osascript = bin.resolve("osascript");
        Files.writeString(osascript, script, StandardCharsets.UTF_8);
        setExecutable(osascript);
    }

    private static void writeOsMacosTrash(Path dir) throws Exception {
        List<String> trashRows = new ArrayList<>();
        trashRows.add("# fixture: macOS Finder trash via AppleScript (OSXTrash)");
        trashRows.add(sourceHeader("OSXTrash getItemCount/empty/open/isTrashFile/canMoveToTrash/moveToTrashViaAppleScript"));
        trashRows.add("# regenerated_by: scripts/gen-fixtures.sh");
        trashRows.add("# host: macOS");
        trashRows.add("# input: scenarios hardcoded in Fixtures.java (fake osascript on PATH)");
        trashRows.add("# columns: case_id key name value");
        trashRows.add("case_id\tkey\tname\tvalue");
        List<String> appRows = new ArrayList<>();
        appRows.add("# fixture: AppleScript execution (AppleScript.execute via fake osascript)");
        appRows.add(sourceHeader("AppleScript.execute/getScriptEncoding"));
        appRows.add("# regenerated_by: scripts/gen-fixtures.sh");
        appRows.add("# columns: case_id script success output");
        appRows.add("case_id\tscript\tsuccess\toutput");
        Path root = Files.createTempDirectory("mc-os-macos-trash-");
        try {
            String[][] scenarios = {
                    // caseId, count_out, count_exit, empty_exit, open_exit, move_exit, default_out, default_exit
                    {"trash_normal", " 3\n", "0", "0", "0", "0", "2\n", "0"},
                    {"trash_count_nan", "three\n", "0", "0", "0", "0", "2\n", "0"},
                    {"trash_count_fail", "error\n", "1", "0", "0", "0", "2\n", "0"},
                    {"trash_actions_fail", "", "1", "1", "1", "1", "2\n", "0"},
                    {"applescript_ok", "0\n", "0", "0", "0", "0", "2\n", "0"},
                    {"applescript_error", "0\n", "0", "0", "0", "0", "syntax error\n", "1"},
            };
            for (String[] scenario : scenarios) {
                String caseId = scenario[0];
                Path bin = root.resolve("bin-" + caseId);
                Path ctl = root.resolve("ctl-" + caseId);
                Path home = root.resolve("home-" + caseId);
                Files.createDirectories(bin);
                Files.createDirectories(ctl);
                Files.createDirectories(home);
                writeFakeOsascript(bin);
                Files.writeString(ctl.resolve("count_out"), scenario[1], StandardCharsets.UTF_8);
                Files.writeString(ctl.resolve("count_exit"), scenario[2], StandardCharsets.UTF_8);
                Files.writeString(ctl.resolve("empty_exit"), scenario[3], StandardCharsets.UTF_8);
                Files.writeString(ctl.resolve("open_exit"), scenario[4], StandardCharsets.UTF_8);
                Files.writeString(ctl.resolve("move_exit"), scenario[5], StandardCharsets.UTF_8);
                Files.writeString(ctl.resolve("default_out"), scenario[6], StandardCharsets.UTF_8);
                Files.writeString(ctl.resolve("default_exit"), scenario[7], StandardCharsets.UTF_8);
                Path log = root.resolve("log-" + caseId + ".txt");
                Files.writeString(log, "", StandardCharsets.UTF_8);
                ProcessBuilder pb = osMacosChildBuilder(dir, home.toString(), "osmacos-trash", caseId);
                pb.environment().remove("HOME");
                pb.environment().remove("PATH");
                pb.environment().put("HOME", home.toString());
                pb.environment().put("PATH", bin.toString());
                pb.environment().put("OS_FAKE_LOG", log.toString());
                pb.environment().put("OS_FAKE_CTL", ctl.toString());
                String output = runChild(pb, dir);
                for (String line : output.split("\n")) {
                    if (!line.startsWith("ROW\t")) {
                        continue;
                    }
                    String[] cols = line.split("\t", -1);
                    if (cols[1].equals("applescript")) {
                        appRows.add(String.join("\t", caseId, cols[2], cols[3], cols[4]));
                    } else if (cols[1].equals("result")) {
                        continue;
                    } else {
                        trashRows.add(String.join("\t", caseId, cols[1], cols[2], cols[3]));
                    }
                }
            }
        } finally {
            deleteRecursively(root);
        }
        writeLines(dir.resolve("trash.tsv"), trashRows);
        writeLines(dir.resolve("applescript.tsv"), appRows);
    }

    private static List<String[]> readOsascriptLog(String logPath) throws Exception {
        List<String[]> result = new ArrayList<>();
        String content = Files.readString(Path.of(logPath), StandardCharsets.UTF_8);
        for (String record : content.split("ARGS\t", -1)) {
            if (record.isEmpty()) {
                continue;
            }
            int newline = record.indexOf('\n');
            String args = newline >= 0 ? record.substring(0, newline) : record;
            String script = "";
            String beginMarker = "SCRIPT_BEGIN\n";
            int begin = record.indexOf(beginMarker);
            if (begin >= 0) {
                int start = begin + beginMarker.length();
                int end = record.lastIndexOf("\nSCRIPT_END");
                if (end >= start) {
                    script = record.substring(start, end);
                }
            }
            result.add(new String[]{args, script});
        }
        return result;
    }

    private static void osMacosTrashProbe(String caseId) throws Exception {
        String logPath = System.getenv("OS_FAKE_LOG");
        OSXTrash trash = new OSXTrash();
        Method move = OSXTrash.class.getDeclaredMethod("moveToTrashViaAppleScript", List.class);
        move.setAccessible(true);
        switch (caseId) {
            case "trash_normal" -> {
                AbstractFile workFile = FileFactory.getFile("/tmp/work/a.txt");
                System.out.println("ROW\tcan_move\tlocal\t" + (trash.canMoveToTrash(workFile) ? "1" : "0"));
                for (String path : List.of("/Users/fixture/.Trash", "/Users/fixture/.Trash/file.txt",
                        "/Users/fixture/Documents/file.txt")) {
                    System.out.println("ROW\tis_trash\t" + escapeField(path) + "\t"
                            + (trash.isTrashFile(FileFactory.getFile(path)) ? "1" : "0"));
                }
                System.out.println("ROW\tcan_empty\t-\t" + (trash.canEmpty() ? "1" : "0"));
                System.out.println("ROW\tcan_open\t-\t" + (trash.canOpen() ? "1" : "0"));
                System.out.println("ROW\tcount\t-\t" + trash.getItemCount());
                System.out.println("ROW\tempty\t-\t" + (trash.empty() ? "1" : "0"));
                trash.open();
                List<AbstractFile> files = List.of(FileFactory.getFile("/tmp/work/a file.txt"),
                        FileFactory.getFile("/tmp/work/b.txt"));
                System.out.println("ROW\tmove\t-\t" + ((Boolean) move.invoke(trash, files) ? "1" : "0"));
                List<String[]> log = readOsascriptLog(logPath);
                String[] ops = {"count", "empty", "open", "move"};
                for (int i = 0; i < ops.length && i < log.size(); i++) {
                    System.out.println("ROW\tscript\t" + ops[i] + "\t" + escapeField(log.get(i)[1]));
                    System.out.println("ROW\targs\t" + ops[i] + "\t" + escapeField(log.get(i)[0]));
                }
            }
            case "trash_count_nan", "trash_count_fail" ->
                    System.out.println("ROW\tcount\t-\t" + trash.getItemCount());
            case "trash_actions_fail" -> {
                System.out.println("ROW\tcount\t-\t" + trash.getItemCount());
                System.out.println("ROW\tempty\t-\t" + (trash.empty() ? "1" : "0"));
                trash.open();
                List<AbstractFile> files = List.of(FileFactory.getFile("/tmp/work/a.txt"));
                System.out.println("ROW\tmove\t-\t" + ((Boolean) move.invoke(trash, files) ? "1" : "0"));
            }
            case "applescript_ok", "applescript_error" -> {
                String script = caseId.equals("applescript_ok")
                        ? "count {\"How\", \"many\", \"items\", \"in\", \"this\", \"list\"}"
                        : "blah";
                StringBuilder output = new StringBuilder();
                boolean ok = AppleScript.execute(script, output);
                System.out.println("ROW\tapplescript\t" + escapeField(script) + "\t"
                        + (ok ? "1" : "0") + "\t" + escapeField(output.toString()));
            }
            default -> throw new IllegalArgumentException("unknown trash scenario: " + caseId);
        }
    }

    private static void writeOsMacosComments(Path dir) throws Exception {
        List<String> rows = new ArrayList<>();
        rows.add("# fixture: Finder/Spotlight comment binary plist parsing (OSXFileUtils + dd-plist)");
        rows.add(sourceHeader("OSXFileUtils.getSpotlightComment + BinaryPropertyListWriter"));
        rows.add("# regenerated_by: scripts/gen-fixtures.sh");
        rows.add("# host: macOS (uses XAttrUtils/getxattr for temp files)");
        rows.add("# note: invalid case: Java throws unchecked IllegalArgumentException from dd-plist; port returns None");
        rows.add("# columns: case_id hex comment");
        rows.add("case_id\thex\tcomment");
        Path home = Files.createTempDirectory("mc-os-macos-comment-home-");
        try {
            ProcessBuilder pb = osMacosChildBuilder(dir, home.toString(), "osmacos-comment");
            pb.environment().remove("HOME");
            pb.environment().put("HOME", home.toString());
            String output = runChild(pb, dir);
            for (String line : output.split("\n")) {
                if (!line.startsWith("ROW\t")) {
                    continue;
                }
                String[] cols = line.split("\t", -1);
                rows.add(String.join("\t", cols[2], cols[3], cols[4]));
            }
        } finally {
            deleteRecursively(home);
        }
        writeLines(dir.resolve("comments.tsv"), rows);
    }

    private static void osMacosCommentProbe() throws Exception {
        Path dir = Files.createTempDirectory("mc-os-macos-comment-");
        try {
            String[][] cases = {
                    {"ascii", "hello world"},
                    {"unicode", "Привет, мир"},
                    {"multiline", "line1\nline2"},
                    {"emoji", "😀 emoji"},
                    {"empty", ""},
            };
            for (String[] item : cases) {
                Path file = dir.resolve(item[0] + ".txt");
                Files.writeString(file, "x", StandardCharsets.UTF_8);
                byte[] plist = BinaryPropertyListWriter.writeToArray(new NSString(item[1]));
                XAttrUtils.write(file.toString(), XAttrUtils.COMMENT, plist);
                byte[] read = XAttrUtils.read(file.toString(), XAttrUtils.COMMENT);
                String comment = OSXFileUtils.getSpotlightComment(FileFactory.getFile(file.toString()));
                System.out.println("ROW\tcomment\t" + item[0] + "\t"
                        + (read == null ? "-" : hex(read)) + "\t"
                        + (comment == null ? "-" : escapeField(comment)));
            }
            Path noAttr = dir.resolve("no_attr.txt");
            Files.writeString(noAttr, "x", StandardCharsets.UTF_8);
            String noComment = OSXFileUtils.getSpotlightComment(FileFactory.getFile(noAttr.toString()));
            System.out.println("ROW\tcomment\tno_xattr\t-\t" + (noComment == null ? "-" : escapeField(noComment)));
            Path invalid = dir.resolve("invalid.txt");
            Files.writeString(invalid, "x", StandardCharsets.UTF_8);
            byte[] invalidBytes = "not a plist".getBytes(StandardCharsets.UTF_8);
            XAttrUtils.write(invalid.toString(), XAttrUtils.COMMENT, invalidBytes);
            String invalidComment;
            try {
                invalidComment = OSXFileUtils.getSpotlightComment(FileFactory.getFile(invalid.toString()));
            } catch (RuntimeException e) {
                // Java-оригинал не ловит IllegalArgumentException от dd-plist;
                // порт возвращает None (docs/BACKLOG.md #80).
                invalidComment = null;
            }
            System.out.println("ROW\tcomment\tinvalid\t" + hex(invalidBytes) + "\t"
                    + (invalidComment == null ? "-" : escapeField(invalidComment)));
        } finally {
            deleteRecursively(dir);
        }
    }

    // -------------------------------------------------------------- process

    private static void generateProcess(Path dir) throws Exception {
        Files.createDirectories(dir);
        writeProcessTokens(dir.resolve("tokens.tsv"));
        writeProcessAsyncListener(dir.resolve("async_listener.tsv"));
    }

    private static void writeProcessTokens(Path out) throws Exception {
        String[][] cases = {
                { "empty", "" },
                { "only_spaces", "   \t\n\r\f  " },
                { "single", "ls" },
                { "simple", "ls -la" },
                { "multiple_separators", "  ls \t\n -la  " },
                { "form_feed", "a\fb\fc" },
                { "quotes_kept", "echo 'a b' \"c d\"" },
                { "backslash_kept", "echo a\\b" },
                { "unicode_space_not_delimiter", "a\u00A0b c" },
                { "unicode_words", "echo привет мир" },
                { "tabs_and_newlines", "one\ttwo\nthree\rfour" },
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: ProcessRunner.execute(String) tokenisation via java.util.StringTokenizer");
        lines.add(sourceHeader("java.util.StringTokenizer (default delimiters)"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id command tokens");
        lines.add(String.join("\t", "case_id", "command", "tokens"));
        for (String[] c : cases) {
            StringTokenizer parser = new StringTokenizer(c[1]);
            List<String> tokens = new ArrayList<>();
            while (parser.hasMoreTokens()) {
                tokens.add(parser.nextToken());
            }
            String joined = String.join("|", tokens);
            lines.add(String.join("\t", c[0], field(c[1]), field(joined)));
        }
        writeLines(out, lines);
    }

    private static void writeProcessAsyncListener(Path out) throws Exception {
        Class<?> listenerClass = Class.forName("com.mucommander.process.AsyncProcessListener");
        Constructor<?> constructor = listenerClass.getDeclaredConstructor();
        constructor.setAccessible(true);
        Method processOutput = listenerClass.getDeclaredMethod("processOutput", String.class);
        processOutput.setAccessible(true);
        Method processDied = listenerClass.getDeclaredMethod("processDied", int.class);
        processDied.setAccessible(true);
        Method toCompletionStage = listenerClass.getDeclaredMethod("toCompletionStage");
        toCompletionStage.setAccessible(true);

        String[][] cases = {
                { "exit_zero_with_output", "0", "some output" },
                { "exit_zero_empty", "0", "" },
                { "exit_nonzero_trims", "2", "  boom \t\n" },
                { "exit_nonzero_empty", "1", "" },
                { "exit_nonzero_spaces_only", "3", " \t\n" },
                { "exit_nonzero_nbsp_kept", "1", "\u00A0x\u00A0" },
                { "exit_nonzero_control_trimmed", "1", "\u0001x\u0007" },
                { "exit_negative", "-1", "killed" },
        };
        List<String> lines = new ArrayList<>();
        lines.add("# fixture: AsyncProcessListener output accumulation and trim");
        lines.add(sourceHeader("AsyncProcessListener.processOutput/processDied/toCompletionStage"));
        lines.add("# regenerated_by: scripts/gen-fixtures.sh");
        lines.add("# columns: case_id return_value output result");
        lines.add(String.join("\t", "case_id", "return_value", "output", "result"));
        for (String[] c : cases) {
            Object listener = constructor.newInstance();
            if (!c[2].isEmpty()) {
                processOutput.invoke(listener, c[2]);
            }
            processDied.invoke(listener, Integer.parseInt(c[1]));
            @SuppressWarnings("unchecked")
            CompletionStage<Optional<String>> stage =
                    (CompletionStage<Optional<String>>) toCompletionStage.invoke(listener);
            Optional<String> result = stage.toCompletableFuture().getNow(null);
            String rendered = result == null
                    ? "<pending>"
                    : result.isEmpty() ? "<none>" : field(result.get());
            lines.add(String.join("\t", c[0], c[1], field(c[2]), rendered));
        }
        writeLines(out, lines);
    }
}
