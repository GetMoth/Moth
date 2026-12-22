package app.getmoth.moth

import android.Manifest
import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.ContextCompat
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequest
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import org.json.JSONArray
import org.json.JSONObject
import java.util.concurrent.TimeUnit

// The ongoing "Playing <game>" line with a running clock while a game paired in Moth is in front (G2).
// Rust decides everything (MothNative.note -> moth_core::phone_glance::note): whether to show it, the
// words in the person's language, the channel, and when to look again. This file only reads the phone's
// usage events for the paired packages, shows or removes the notification, and schedules the next look.
// The same plan carries one "Playing <game> on <device>" line per paired device recording a game
// ("elsewhere", src-tauri/src/playing_elsewhere.rs), on its own channel, shown and removed the same way.
// Nothing is shown without Android's notification permission (Android 13+) or with the channel blocked.
object PlayingLine {
    private const val WORK = "moth-playing"
    private const val DEFAULT_LOOK_BACK_MS = 6L * 3600 * 1000
    private const val SOON_MS = 30_000L

    // Play was pressed: a look soon replaces any look already waiting.
    fun checkSoon(context: Context) = schedule(context, SOON_MS, ExistingWorkPolicy.REPLACE)

    // A look asking for the next one appends it, so it never cancels itself while it runs; the periodic job
    // adds one only when none is waiting.
    private fun schedule(context: Context, delayMs: Long, policy: ExistingWorkPolicy) {
        val request = OneTimeWorkRequest.Builder(PlayingWorker::class.java).setInitialDelay(delayMs, TimeUnit.MILLISECONDS).build()
        WorkManager.getInstance(context).enqueueUniqueWork(WORK, policy, request)
    }

    fun forget(context: Context) {
        WorkManager.getInstance(context).cancelUniqueWork(WORK)
        val manager = NotificationManagerCompat.from(context)
        manager.cancel(NOTE_ID)
        for (id in ELSEWHERE_FIRST_ID until ELSEWHERE_FIRST_ID + ELSEWHERE_SLOTS) manager.cancel(id)
    }

    // moth_core::phone_glance::NOTE_ID, for removing the line when Rust shows none.
    private const val NOTE_ID = 7103
    // moth_core::playing_elsewhere::FIRST_ID and SLOTS: the ids of the lines for games on the paired devices.
    private const val ELSEWHERE_FIRST_ID = 7110
    private const val ELSEWHERE_SLOTS = 16

    // One look: read, ask Rust, show or remove, maybe look again. Answers a line for the pending log.
    // notify() runs only after allowed() saw the permission (Android 13+) and Moth's notifications on.
    @SuppressLint("MissingPermission")
    fun check(context: Context, fromLook: Boolean): String {
        val dataDir = UsageOutbox.dataDir(context) ?: return "INFO|playing|check skipped reason=no_snapshot_yet"
        val packages = UsageOutbox.watched(context)
        val now = System.currentTimeMillis()
        val events = JSONArray()
        val read = packages.isNotEmpty() && UsageOutbox.hasAccess(context)
        var from: Long = now
        if (read) {
            val playing = Glance.read(dataDir)?.optJSONObject("playing")
            val lookBack = playing?.optLong("look_back_ms", DEFAULT_LOOK_BACK_MS) ?: DEFAULT_LOOK_BACK_MS
            val readFrom = playing?.optJSONObject("last_look")?.optLong("read_from_ms", 0L) ?: 0L
            from = maxOf(now - lookBack, readFrom)
            for (r in UsageOutbox.query(context, packages, from, now)) events.put(JSONObject().put("package", r.packageName).put("at", r.at).put("kind", r.kind))
        }
        val plan = MothNative.note(dataDir, if (read) events.toString() else "", from, now, UsageOutbox.isUnmetered(context))?.let { runCatching { JSONObject(it) }.getOrNull() }
            ?: return "WARN|playing|check skipped reason=no_answer"
        val others = plan.optJSONObject("elsewhere")?.let { elsewhere(context, it, now) } ?: "none"
        val show = plan.optJSONObject("show")
        val manager = NotificationManagerCompat.from(context)
        if (show == null) {
            manager.cancel(NOTE_ID)
        } else if (!allowed(context, plan)) {
            return "INFO|playing|line not shown reason=notifications_off elsewhere=$others"
        } else {
            channel(context, plan)
            try {
                manager.notify(show.optInt("id", NOTE_ID), line(context, plan.optString("channel_id"), show, now))
            } catch (e: SecurityException) {
                return "WARN|playing|line not shown reason=no_permission elsewhere=$others"
            }
        }
        val recheck = plan.optLong("recheck_ms", 0L)
        if (recheck > 0) schedule(context, recheck, if (fromLook) ExistingWorkPolicy.APPEND_OR_REPLACE else ExistingWorkPolicy.KEEP)
        return "INFO|playing|checked shown=${show != null} events=${events.length()} elsewhere=$others"
    }

    // The lines for games the paired devices are recording (moth_core::playing_elsewhere): Rust lists the
    // ones to show, each with its own id, and every other id of its range to remove. Answers what it did.
    @SuppressLint("MissingPermission")
    private fun elsewhere(context: Context, part: JSONObject, now: Long): String {
        val manager = NotificationManagerCompat.from(context)
        val gone = part.optJSONArray("gone")
        if (gone != null) for (i in 0 until gone.length()) manager.cancel(gone.optInt(i))
        val show = part.optJSONArray("show")
        if (show == null || show.length() == 0) return "0"
        if (!allowed(context, part)) return "off"
        channel(context, part)
        for (i in 0 until show.length()) {
            val one = show.optJSONObject(i) ?: continue
            try {
                manager.notify(one.optInt("id"), line(context, part.optString("channel_id"), one, now))
            } catch (e: SecurityException) {
                return "no_permission"
            }
        }
        return show.length().toString()
    }

    // One ongoing, silent line with a clock running from since_ms; it opens Moth. Android removes it by itself
    // after timeout_ms when Rust gives one and no look shows it again.
    private fun line(context: Context, channelId: String, show: JSONObject, now: Long): Notification {
        val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        val builder = NotificationCompat.Builder(context, channelId)
            .setSmallIcon(R.drawable.ic_moth_playing)
            .setContentTitle(show.optString("title"))
            .setContentText(show.optString("text"))
            .setWhen(show.optLong("since_ms", now))
            .setShowWhen(true)
            .setUsesChronometer(true)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setSilent(true)
            .setPriority(NotificationCompat.PRIORITY_LOW)
            .setCategory(NotificationCompat.CATEGORY_STATUS)
            .setContentIntent(open)
        val timeout = show.optLong("timeout_ms", 0L)
        if (timeout > 0) builder.setTimeoutAfter(timeout)
        return builder.build()
    }

    private fun allowed(context: Context, plan: JSONObject): Boolean {
        if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return false
        val manager = NotificationManagerCompat.from(context)
        if (!manager.areNotificationsEnabled()) return false
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val existing = (context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).getNotificationChannel(plan.optString("channel_id"))
            if (existing != null && existing.importance == NotificationManager.IMPORTANCE_NONE) return false
        }
        return true
    }

    // Creating a channel that exists only updates its name and description, so a language change carries over.
    private fun channel(context: Context, plan: JSONObject) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val channel = NotificationChannel(plan.optString("channel_id"), plan.optString("channel_name"), NotificationManager.IMPORTANCE_LOW)
        channel.description = plan.optString("channel_description")
        channel.setShowBadge(false)
        (context.getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager).createNotificationChannel(channel)
    }
}

class PlayingWorker(context: Context, params: WorkerParameters) : Worker(context, params) {
    override fun doWork(): Result {
        return try {
            UsageOutbox.pendingLine(applicationContext, PlayingLine.check(applicationContext, fromLook = true))
            Result.success()
        } catch (e: Exception) {
            UsageOutbox.pending(applicationContext, "WARN", "playing", "check failed reason=${e.javaClass.simpleName}")
            Result.success()
        }
    }
}
