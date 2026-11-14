package com.shone93.moth

import android.app.AppOpsManager
import android.app.usage.UsageEvents
import android.app.usage.UsageStatsManager
import android.content.Context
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

    fun lastBackground(context: Context): Long? = prefs(context).getLong(KEY_LAST_BACKGROUND, 0L).takeIf { it > 0 }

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
        val work = WorkManager.getInstance(context)
        if (packages.isEmpty()) {
            edit.apply()
            work.cancelUniqueWork(WORK)
            return "WARN|usage|background read cancelled mapped=0"
        }
        if (!prefs(context).contains(KEY_CURSOR)) edit.putLong(KEY_CURSOR, System.currentTimeMillis())
        edit.apply()
        val request = PeriodicWorkRequest.Builder(UsageWorker::class.java, 15, TimeUnit.MINUTES).build()
        work.enqueueUniquePeriodicWork(WORK, ExistingPeriodicWorkPolicy.KEEP, request)
        val next = System.currentTimeMillis() + TimeUnit.MINUTES.toMillis(15)
        return "INFO|usage|background read scheduled mapped=${packages.size} next_run_at_ms=$next"
    }

    @Synchronized
    fun forget(context: Context) {
        WorkManager.getInstance(context).cancelUniqueWork(WORK)
        prefs(context).edit().clear().commit()
        file(context).delete()
        File(context.filesDir, "$FILE.tmp").delete()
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
        return try {
            UsageOutbox.collect(applicationContext)
            Result.success()
        } catch (e: Exception) {
            UsageOutbox.pending(applicationContext, "WARN", "usage", "background pass failed reason=${e.javaClass.simpleName}")
            Result.retry()
        }
    }
}
