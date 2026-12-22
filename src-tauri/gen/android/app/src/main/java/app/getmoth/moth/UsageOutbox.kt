package app.getmoth.moth

import android.app.AppOpsManager
import android.app.usage.UsageEvents
import android.app.usage.UsageStatsManager
import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.Build
import android.os.Process
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.PeriodicWorkRequest
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import org.json.JSONObject
import java.io.File
import java.util.concurrent.TimeUnit

class UsageRow(val packageName: String, val at: Long, val kind: String)

object UsageOutbox {
    private const val PREFS = "moth_usage"
    private const val KEY_PACKAGES = "packages"
    private const val KEY_CURSOR = "cursor"
    private const val KEY_PENDING_LOG = "pending_log"
    private const val KEY_LAST_BACKGROUND = "last_background"
    // The data folder Rust named with the last widget snapshot (G2), and whether the consoles want the job (G6).
    private const val KEY_DATA_DIR = "data_dir"
    private const val KEY_CONSOLES = "consoles"
    private const val FILE = "usage_outbox.jsonl"
    private const val OLDEST_LOOK_BACK_MS = 30L * 24 * 3600 * 1000
    private const val WORK = "moth-usage-backfill"

    fun hasAccess(context: Context): Boolean {
        val ops = context.getSystemService(Context.APP_OPS_SERVICE) as AppOpsManager
        val mode = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ops.unsafeCheckOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
        } else {
            @Suppress("DEPRECATION")
            ops.checkOpNoThrow(AppOpsManager.OPSTR_GET_USAGE_STATS, Process.myUid(), context.packageName)
        }
        if (mode == AppOpsManager.MODE_ALLOWED) return true
        return mode == AppOpsManager.MODE_DEFAULT && context.checkCallingOrSelfPermission(android.Manifest.permission.PACKAGE_USAGE_STATS) == android.content.pm.PackageManager.PERMISSION_GRANTED
    }

    fun query(context: Context, wanted: Set<String>, since: Long, until: Long): List<UsageRow> {
        val manager = context.getSystemService(Context.USAGE_STATS_SERVICE) as UsageStatsManager
        val events = manager.queryEvents(since, until)
        val out = ArrayList<UsageRow>()
        val event = UsageEvents.Event()
        while (events.hasNextEvent()) {
            events.getNextEvent(event)
            if (event.packageName !in wanted) continue
            val kind = when (event.eventType) {
                UsageEvents.Event.ACTIVITY_RESUMED -> "resumed"
                UsageEvents.Event.ACTIVITY_PAUSED -> "paused"
                else -> continue
            }
            out.add(UsageRow(event.packageName, event.timeStamp, kind))
        }
        return out
    }

    private val INTERVALS = mapOf("yearly" to UsageStatsManager.INTERVAL_YEARLY, "monthly" to UsageStatsManager.INTERVAL_MONTHLY, "weekly" to UsageStatsManager.INTERVAL_WEEKLY, "daily" to UsageStatsManager.INTERVAL_DAILY)

    // The phone's own foreground totals per package and interval kind; Rust picks the largest and keeps the rest of the logic.
    fun totals(context: Context, wanted: Set<String>, until: Long): List<Triple<String, String, Long>> {
        val manager = context.getSystemService(Context.USAGE_STATS_SERVICE) as UsageStatsManager
        val sums = HashMap<Pair<String, String>, Long>()
        for ((name, interval) in INTERVALS) {
            for (s in manager.queryUsageStats(interval, 0L, until)) {
                if (s.packageName in wanted) sums.merge(s.packageName to name, s.totalTimeInForeground, Long::plus)
            }
        }
        return sums.map { Triple(it.key.first, it.key.second, it.value) }
    }

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private fun file(context: Context) = File(context.filesDir, FILE)

    // Work that runs while Rust is down appends here; Rust folds the file into its log at the next start.
    @Synchronized
    fun pending(context: Context, level: String, area: String, message: String) {
        val path = prefs(context).getString(KEY_PENDING_LOG, null) ?: return
        try {
            File(path).appendText("${System.currentTimeMillis()}|$level|$area|$message\n")
        } catch (e: Exception) {
        }
    }

    // A whole "LEVEL|area|message" line, as plugin answers and the Rust pass give them.
    fun pendingLine(context: Context, line: String) {
        val parts = line.split("|", limit = 3)
        if (parts.size == 3) pending(context, parts[0], parts[1], parts[2])
    }

    fun lastBackground(context: Context): Long? = prefs(context).getLong(KEY_LAST_BACKGROUND, 0L).takeIf { it > 0 }

    fun dataDir(context: Context): String? = prefs(context).getString(KEY_DATA_DIR, null)

    fun watched(context: Context): Set<String> = prefs(context).getStringSet(KEY_PACKAGES, emptySet()) ?: emptySet()

    // Rust wrote the widget snapshot: remember where, and whether the consoles want the periodic job.
    @Synchronized
    fun glanceWritten(context: Context, dataDir: String, consoles: Boolean, pendingLog: String?): String {
        val edit = prefs(context).edit().putString(KEY_DATA_DIR, dataDir).putBoolean(KEY_CONSOLES, consoles)
        if (pendingLog != null) edit.putString(KEY_PENDING_LOG, pendingLog)
        edit.commit()
        return schedule(context)
    }

    // One periodic job serves four things: reading usage for mapped games, the consoles when no computer
    // is on (G6), keeping a placed widget fresh (G2), and the lines for games on the paired devices. It runs
    // while any of them wants it; Rust reports the consoles and the paired devices' lines together as KEY_CONSOLES.
    @Synchronized
    fun schedule(context: Context): String {
        val mapped = watched(context).size
        val consoles = prefs(context).getBoolean(KEY_CONSOLES, false)
        val widgets = MothWidget.placed(context)
        val work = WorkManager.getInstance(context)
        if (mapped == 0 && !consoles && !widgets) {
            work.cancelUniqueWork(WORK)
            return "WARN|usage|background read cancelled mapped=0"
        }
        val request = PeriodicWorkRequest.Builder(UsageWorker::class.java, 15, TimeUnit.MINUTES).build()
        work.enqueueUniquePeriodicWork(WORK, ExistingPeriodicWorkPolicy.KEEP, request)
        val next = System.currentTimeMillis() + TimeUnit.MINUTES.toMillis(15)
        return "INFO|usage|background read scheduled mapped=$mapped consoles=$consoles widgets=$widgets next_run_at_ms=$next"
    }

    // True only when the active network is unmetered (e.g. Wi-Fi, not mobile data).
    // Background network work (console checks, Drive/LAN sync, LAN playing probes) waits for this,
    // while offline work (usage reads, local folder sync, widget redraws, local playing line) always runs.
    fun isUnmetered(context: Context): Boolean = try {
        val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
        val caps = cm?.activeNetwork?.let { cm.getNetworkCapabilities(it) }
        caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) == true
    } catch (e: Exception) {
        false
    }

    // After the usage read: the Rust pass (consoles, sync, snapshot), the widget, and the playing line.
    fun rustSteps(context: Context) {
        val dir = dataDir(context)
        val widgets = MothWidget.placed(context)
        val consoles = prefs(context).getBoolean(KEY_CONSOLES, false)
        if (dir != null && (widgets || consoles)) {
            val answer = MothNative.pass(dir, widgets, isUnmetered(context))?.let { runCatching { JSONObject(it) }.getOrNull() }
            if (answer == null) {
                pending(context, "WARN", "background", "rust pass not run reason=no_answer")
            } else {
                answer.optJSONArray("log")?.let { lines -> for (i in 0 until lines.length()) pendingLine(context, lines.optString(i)) }
                if (!answer.isNull("consoles") && answer.optBoolean("consoles") != consoles) {
                    prefs(context).edit().putBoolean(KEY_CONSOLES, answer.optBoolean("consoles")).commit()
                    pendingLine(context, schedule(context))
                }
                if (answer.optBoolean("widget")) MothWidget.redraw(context)
            }
        }
        // Every run, not only with mapped packages: the same look shows the lines for games on the paired devices.
        pendingLine(context, PlayingLine.check(context, fromLook = false))
    }

    fun oldestUsage(context: Context): Long? {
        if (!hasAccess(context)) return null
        val manager = context.getSystemService(Context.USAGE_STATS_SERVICE) as UsageStatsManager
        val now = System.currentTimeMillis()
        val events = manager.queryEvents(now - OLDEST_LOOK_BACK_MS, now)
        val event = UsageEvents.Event()
        return if (events.hasNextEvent()) {
            events.getNextEvent(event)
            event.timeStamp
        } else {
            null
        }
    }

    @Synchronized
    fun watch(context: Context, packages: Set<String>, pendingLog: String?): String {
        val edit = prefs(context).edit().putStringSet(KEY_PACKAGES, packages)
        if (pendingLog != null) edit.putString(KEY_PENDING_LOG, pendingLog)
        if (packages.isNotEmpty() && !prefs(context).contains(KEY_CURSOR)) edit.putLong(KEY_CURSOR, System.currentTimeMillis())
        edit.commit()
        return schedule(context)
    }

    // Delete all: the job, the outbox, the settings (the data folder with them) and the playing line go;
    // a placed widget goes back to "Open Moth".
    @Synchronized
    fun forget(context: Context) {
        WorkManager.getInstance(context).cancelUniqueWork(WORK)
        PlayingLine.forget(context)
        prefs(context).edit().clear().commit()
        file(context).delete()
        File(context.filesDir, "$FILE.tmp").delete()
        MothWidget.redraw(context)
    }

    @Synchronized
    fun collect(context: Context) {
        val prefs = prefs(context)
        val wanted = prefs.getStringSet(KEY_PACKAGES, emptySet()) ?: emptySet()
        if (wanted.isEmpty()) {
            pending(context, "INFO", "usage", "background pass skipped reason=no_mapped_package")
            return
        }
        if (!hasAccess(context)) {
            pending(context, "WARN", "usage", "background pass skipped reason=no_usage_access")
            return
        }
        val now = System.currentTimeMillis()
        val since = prefs.getLong(KEY_CURSOR, now)
        pending(context, "INFO", "usage", "background pass started since_ms=$since until_ms=$now mapped=${wanted.size}")
        val rows = query(context, wanted, since, now)
        pending(context, "INFO", "usage", "background pass finished kept=${rows.size}")
        prefs.edit().putLong(KEY_LAST_BACKGROUND, now).apply()
        if (rows.isNotEmpty()) {
            file(context).appendText(rows.joinToString("") { JSONObject().put("package", it.packageName).put("at", it.at).put("kind", it.kind).toString() + "\n" })
        }
        prefs.edit().putLong(KEY_CURSOR, now).apply()
    }

    @Synchronized
    fun read(context: Context, since: Long): List<UsageRow> {
        val f = file(context)
        if (!f.isFile) return emptyList()
        return f.readLines().mapNotNull { line ->
            try {
                val o = JSONObject(line)
                UsageRow(o.getString("package"), o.getLong("at"), o.getString("kind"))
            } catch (e: Exception) {
                null
            }
        }.filter { it.at >= since }
    }

    @Synchronized
    fun trim(context: Context, before: Long) {
        val f = file(context)
        if (!f.isFile) return
        val keep = read(context, before)
        val tmp = File(f.parentFile, "$FILE.tmp")
        tmp.writeText(keep.joinToString("") { JSONObject().put("package", it.packageName).put("at", it.at).put("kind", it.kind).toString() + "\n" })
        if (!tmp.renameTo(f)) {
            f.delete()
            tmp.renameTo(f)
        }
    }
}

class UsageWorker(context: Context, params: WorkerParameters) : Worker(context, params) {
    override fun doWork(): Result {
        val read = try {
            UsageOutbox.collect(applicationContext)
            true
        } catch (e: Exception) {
            UsageOutbox.pending(applicationContext, "WARN", "usage", "background pass failed reason=${e.javaClass.simpleName}")
            false
        }
        try {
            UsageOutbox.rustSteps(applicationContext)
        } catch (e: Exception) {
            UsageOutbox.pending(applicationContext, "WARN", "background", "rust steps failed reason=${e.javaClass.simpleName}")
        }
        return if (read) Result.success() else Result.retry()
    }
}
