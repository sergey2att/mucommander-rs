import com.mucommander.commons.file.AbstractFile;
import com.mucommander.commons.file.FileFactory;
import com.mucommander.commons.file.archive.ArchiveEntryIterator;
import com.mucommander.commons.file.archive.zip.ZipArchiveFile;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.Arrays;
import java.util.Locale;
import java.util.zip.Deflater;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

/**
 * Minimal harness for measuring the original Java implementation (muCommander 1.6.3).
 *
 * Commands:
 *   gen-list <dir> <count>
 *   gen-zip <file> <count>
 *   list <dir> <warmups> <runs>
 *   copy <src> <dst> <warmups> <runs>
 *   zip <file> <warmups> <runs>
 *
 * Uses only the classes of the original (commons-file, format-zip) and the JDK.
 */
public final class Bench {
    private Bench() {}

    public static void main(String[] args) throws Exception {
        if (args.length < 2) {
            throw new IllegalArgumentException("usage: Bench <gen-list|gen-zip|list|copy|zip> ...");
        }
        switch (args[0]) {
            case "gen-list" -> genList(Paths.get(args[1]), parseInt(args[2]));
            case "gen-zip" -> genZip(Paths.get(args[1]), parseInt(args[2]));
            case "list" -> runList(args[1], parseInt(args[2]), parseInt(args[3]));
            case "copy" -> runCopy(args[1], args[2], parseInt(args[3]), parseInt(args[4]));
            case "zip" -> runZip(args[1], parseInt(args[2]), parseInt(args[3]));
            default -> throw new IllegalArgumentException("unknown command: " + args[0]);
        }
    }

    private static int parseInt(String value) {
        return Integer.parseInt(value);
    }

    private static void genList(Path dir, int count) throws IOException {
        Files.createDirectories(dir);
        byte[] payload = new byte[4096];
        for (int i = 0; i < payload.length; i++) {
            payload[i] = (byte) ('a' + (i % 26));
        }
        for (int i = 0; i < count; i++) {
            int size = (i * 37) % payload.length;
            byte[] content = size == 0 ? new byte[0] : Arrays.copyOf(payload, size);
            Files.write(dir.resolve(String.format(Locale.ROOT, "f%05d.dat", i)), content);
        }
        System.out.printf(Locale.ROOT, "GENERATED files=%d dir=%s%n", count, dir);
    }

    private static void genZip(Path file, int count) throws IOException {
        Path parent = file.toAbsolutePath().getParent();
        if (parent != null) {
            Files.createDirectories(parent);
        }
        try (ZipOutputStream out = new ZipOutputStream(Files.newOutputStream(file))) {
            out.setLevel(Deflater.DEFAULT_COMPRESSION);
            byte[] payload = "muCommander zip fixture entry payload 0123456789abcdefghijklmnopqrstuvwxyz\n"
                    .getBytes(StandardCharsets.UTF_8);
            for (int i = 0; i < count; i++) {
                String name = String.format(Locale.ROOT, "dir_%02d/file_%05d.txt", i / 100, i);
                ZipEntry entry = new ZipEntry(name);
                out.putNextEntry(entry);
                out.write(payload);
                out.closeEntry();
            }
        }
        System.out.printf(Locale.ROOT, "GENERATED entries=%d file=%s%n", count, file);
    }

    private static void runList(String dirPath, int warmups, int runs) throws Exception {
        checkRuns(warmups, runs);
        AbstractFile dir = FileFactory.getFile(dirPath);
        if (dir == null || !dir.isDirectory()) {
            throw new IllegalStateException("not a directory: " + dirPath);
        }

        double[] lsSamples = new double[runs];
        double[] attrsSamples = new double[runs];
        long checksum = 0;
        int count = 0;

        for (int run = -warmups; run < runs; run++) {
            long t0 = System.nanoTime();
            AbstractFile[] children = dir.ls();
            long t1 = System.nanoTime();
            long sum = 0;
            for (AbstractFile child : children) {
                boolean isDirectory = child.isDirectory();
                boolean hidden = child.isHidden();
                boolean symlink = child.isSymlink();
                long size = isDirectory ? 0 : child.getSize();
                long date = child.getDate();
                String permissions = child.getPermissionsString();
                sum += (isDirectory ? 1 : 0) + (hidden ? 2 : 0) + (symlink ? 4 : 0)
                        + size + date + permissions.length();
            }
            long t2 = System.nanoTime();
            checksum += sum;
            count = children.length;
            if (run >= 0) {
                lsSamples[run] = (t1 - t0) / 1_000_000.0;
                attrsSamples[run] = (t2 - t0) / 1_000_000.0;
            }
        }

        if (count == 0) {
            throw new IllegalStateException("directory is empty: " + dirPath);
        }
        printMetric("list_ls", lsSamples, " count=" + count + " checksum=" + checksum);
        printMetric("list_attrs", attrsSamples, " count=" + count);
    }

    private static void runCopy(String srcPath, String dstPath, int warmups, int runs) throws Exception {
        checkRuns(warmups, runs);
        AbstractFile src = FileFactory.getFile(srcPath);
        if (src == null || src.isDirectory()) {
            throw new IllegalStateException("not a file: " + srcPath);
        }
        long size = src.getSize();
        Path dst = Paths.get(dstPath);
        double[] samples = new double[runs];

        for (int run = -warmups; run < runs; run++) {
            Files.deleteIfExists(dst);
            AbstractFile dstFile = FileFactory.getFile(dstPath);
            if (dstFile == null) {
                throw new IllegalStateException("cannot create destination: " + dstPath);
            }
            long t0 = System.nanoTime();
            src.copyTo(dstFile);
            long t1 = System.nanoTime();
            if (dstFile.getSize() != size) {
                throw new IOException("copy size mismatch: expected " + size + ", got " + dstFile.getSize());
            }
            if (run >= 0) {
                samples[run] = (t1 - t0) / 1_000_000.0;
            }
        }

        double medianMs = median(samples);
        double mibPerSec = size / (1024.0 * 1024.0) / (medianMs / 1000.0);
        printMetric("copy_file", samples, String.format(Locale.ROOT,
                " size_bytes=%d mib_per_s=%.1f", size, mibPerSec));
    }

    private static void runZip(String zipPath, int warmups, int runs) throws Exception {
        checkRuns(warmups, runs);
        double[] samples = new double[runs];
        int entries = 0;

        for (int run = -warmups; run < runs; run++) {
            AbstractFile file = FileFactory.getFile(zipPath);
            if (file == null || file.isDirectory()) {
                throw new IllegalStateException("not a file: " + zipPath);
            }
            ZipArchiveFile archive = new ZipArchiveFile(file);
            long t0 = System.nanoTime();
            int count = 0;
            try (ArchiveEntryIterator iterator = archive.getEntryIterator()) {
                while (iterator.nextEntry() != null) {
                    count++;
                }
            }
            long t1 = System.nanoTime();
            entries = count;
            if (run >= 0) {
                samples[run] = (t1 - t0) / 1_000_000.0;
            }
        }

        if (entries == 0) {
            throw new IllegalStateException("zip archive has no entries: " + zipPath);
        }
        printMetric("zip_open", samples, " entries=" + entries);
    }

    private static void checkRuns(int warmups, int runs) {
        if (warmups < 0 || runs < 1) {
            throw new IllegalArgumentException("warmups must be >= 0 and runs >= 1");
        }
    }

    private static double median(double[] values) {
        double[] sorted = values.clone();
        Arrays.sort(sorted);
        int n = sorted.length;
        return n % 2 == 1 ? sorted[n / 2] : (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0;
    }

    private static void printMetric(String name, double[] samples, String extra) {
        double[] sorted = samples.clone();
        Arrays.sort(sorted);
        double median = median(samples);
        System.out.printf(Locale.ROOT,
                "METRIC %s median_ms=%.3f min_ms=%.3f max_ms=%.3f runs=%d%s%n",
                name, median, sorted[0], sorted[sorted.length - 1], samples.length, extra);
    }
}
