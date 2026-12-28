package com.mucommander.conf;

/**
 * Test-only accessor to the package-private parts of {@code MuPreferences}
 * used by {@code scripts/gen-fixtures/Fixtures.java} to capture golden
 * fixtures for stage 2.3 ({@code mc-prefs}).
 */
public final class PrefsProbe {
    private PrefsProbe() {}

    /** Creates MuPreferences bound to an explicit file (bypasses the default folder lookup). */
    public static MuPreferences open(String path) throws Exception {
        MuPreferences preferences = new MuPreferences();
        preferences.setConfigurationFile(path);
        return preferences;
    }

    public static void read(MuPreferences preferences) throws Exception {
        preferences.read();
    }

    public static void write(MuPreferences preferences) throws Exception {
        preferences.write();
    }

    /** Overrides PlatformManager's static preferences folder (so write() does not touch the user's home). */
    public static void setPreferencesFolder(String folder) throws Exception {
        PlatformManager.setPreferencesFolder(folder);
    }
}
