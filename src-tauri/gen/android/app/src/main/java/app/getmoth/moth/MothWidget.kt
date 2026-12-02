package app.getmoth.moth

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.view.View
import android.widget.RemoteViews
import org.json.JSONObject
import java.io.File

// The snapshot Rust writes into the data folder (src-tauri/src/phone_glance.rs, shape in
// moth_core::phone_glance::Glance). Kotlin reads it as it is: every word in it is already translated.
object Glance {
    const val FILE = "phone_glance.json"
    // moth_core::phone_glance::VERSION; another version shows "Open Moth" until Moth writes this one.
    const val VERSION = 1

    fun read(dataDir: String): JSONObject? {
        return try {
            JSONObject(File(dataDir, FILE).readText())
        } catch (e: Exception) {
            null
        }
    }
}

// The home-screen widget (G2): tonight's pick with its plan line, and this week's hours against the weekly
// goal. Tapping it opens Moth. It never computes anything: Rust writes the snapshot and calls redraw()
// (MothPlugin.glanceWritten) or the background job does after its pass (UsageOutbox).
class MothWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        manager.updateAppWidget(ids, views(context))
    }

    // The first widget placed, or the last one removed: the periodic job keeps the snapshot fresh only while one is placed.
    override fun onEnabled(context: Context) {
        UsageOutbox.pendingLine(context, UsageOutbox.schedule(context))
    }

    override fun onDisabled(context: Context) {
        UsageOutbox.pendingLine(context, UsageOutbox.schedule(context))
    }

    companion object {
        private fun ids(context: Context): IntArray = AppWidgetManager.getInstance(context).getAppWidgetIds(ComponentName(context, MothWidget::class.java))

        fun placed(context: Context): Boolean = ids(context).isNotEmpty()

        fun redraw(context: Context) {
            val ids = ids(context)
            if (ids.isNotEmpty()) AppWidgetManager.getInstance(context).updateAppWidget(ids, views(context))
        }

        private fun views(context: Context): RemoteViews {
            val v = RemoteViews(context.packageName, R.layout.moth_widget)
            val open = PendingIntent.getActivity(context, 0, Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
            v.setOnClickPendingIntent(R.id.widget_root, open)
            val g = UsageOutbox.dataDir(context)?.let { Glance.read(it) }?.takeIf { it.optInt("version") == Glance.VERSION }
            if (g == null) {
                v.setTextViewText(R.id.widget_title, context.getString(R.string.widget_name))
                v.setTextViewText(R.id.widget_game, context.getString(R.string.widget_empty))
                v.setViewVisibility(R.id.widget_game, View.VISIBLE)
                v.setViewVisibility(R.id.widget_line, View.GONE)
                v.setViewVisibility(R.id.widget_week_row, View.GONE)
                v.setViewVisibility(R.id.widget_week_bar, View.GONE)
                return v
            }
            v.setTextViewText(R.id.widget_title, g.optString("tonight"))
            val game = if (g.isNull("game")) null else g.optString("game")
            v.setTextViewText(R.id.widget_game, game ?: "")
            v.setViewVisibility(R.id.widget_game, if (game == null) View.GONE else View.VISIBLE)
            v.setTextViewText(R.id.widget_line, g.optString("line"))
            v.setViewVisibility(R.id.widget_line, View.VISIBLE)
            v.setTextViewText(R.id.widget_week, g.optString("week"))
            v.setTextViewText(R.id.widget_week_hours, g.optString("week_hours"))
            v.setTextViewText(R.id.widget_week_of, g.optString("week_of"))
            v.setViewVisibility(R.id.widget_week_row, View.VISIBLE)
            val percent = if (g.isNull("week_percent")) -1 else g.optInt("week_percent", -1)
            if (percent >= 0) {
                v.setProgressBar(R.id.widget_week_bar, 100, percent.coerceIn(0, 100), false)
                v.setViewVisibility(R.id.widget_week_bar, View.VISIBLE)
            } else {
                v.setViewVisibility(R.id.widget_week_bar, View.GONE)
            }
            return v
        }
    }
}
