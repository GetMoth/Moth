package app.getmoth.moth

// The two Rust functions the background job calls while Moth's window is not running
// (src-tauri/src/android_background.rs). Each answers JSON text. The library is the app's own
// (libmoth_lib.so); loading it starts nothing of Tauri. A load or call that fails answers null, so the
// job carries on without that step.
object MothNative {
    private val loaded: Boolean by lazy {
        try {
            System.loadLibrary("moth_lib")
            true
        } catch (e: Throwable) {
            false
        }
    }

    @JvmStatic private external fun backgroundPass(dataDir: String, keystore: MothKeystore, widgets: Boolean): String?
    @JvmStatic private external fun playingNote(dataDir: String, events: String, readFromMs: Long, nowMs: Long, keystore: MothKeystore): String?

    // Checks the consoles when the phone's rule says so (G6) and makes the widget snapshot again when it is old.
    fun pass(dataDir: String, widgets: Boolean): String? {
        if (!loaded) return null
        return try {
            backgroundPass(dataDir, MothKeystore, widgets)
        } catch (e: Throwable) {
            null
        }
    }

    // The "Playing" line for these usage events (G2), read from readFromMs up to nowMs, and the lines for games the
    // paired devices are recording, for which Rust may ask them over the LAN with the sync key the keystore opens.
    fun note(dataDir: String, events: String, readFromMs: Long, nowMs: Long): String? {
        if (!loaded) return null
        return try {
            playingNote(dataDir, events, readFromMs, nowMs, MothKeystore)
        } catch (e: Throwable) {
            null
        }
    }
}
