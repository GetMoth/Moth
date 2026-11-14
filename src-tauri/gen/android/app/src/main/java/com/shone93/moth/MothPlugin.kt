package com.shone93.moth

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.net.wifi.WifiManager
import android.provider.Settings
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Path
import android.graphics.RectF
import android.util.Base64
import androidx.core.content.FileProvider
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import java.util.concurrent.Executors
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@InvokeArg
class UsageArgs {
    var packages: List<String> = emptyList()
    var since: Long = 0
    var until: Long = 0
}

@InvokeArg
class WatchArgs {
    var packages: List<String> = emptyList()
    var pendingLog: String? = null
}

@InvokeArg
class ShareArgs {
    lateinit var path: String
    var mime: String = "application/octet-stream"
}

@InvokeArg
class UrlArgs {
    lateinit var url: String
}

@InvokeArg
class SinceArgs {
    var since: Long = 0
}

@InvokeArg
class BeforeArgs {
    var before: Long = 0
}

@InvokeArg
class BytesArgs {
    lateinit var data: String
}

@InvokeArg
class PathArgs {
    lateinit var path: String
}

@InvokeArg
class OnArgs {
    var on: Boolean = false
}

@InvokeArg
class PackageArgs {
    lateinit var packageName: String
}

@TauriPlugin
class MothPlugin(private val activity: Activity) : Plugin(activity) {
    private val context: Context get() = activity.applicationContext

    private val worker = Executors.newSingleThreadExecutor()

    private fun background(invoke: Invoke, failure: String, body: () -> Unit) {
        worker.execute {
            try {
                body()
            } catch (e: Throwable) {
                invoke.reject(failure)
            }
        }
    }

    @Command
    fun hasUsageAccess(invoke: Invoke) {
        invoke.resolve(JSObject().put("granted", UsageOutbox.hasAccess(context)))
    }

    @Command
    fun openUsageSettings(invoke: Invoke) {
        try {
            activity.startActivity(Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject("this phone has no usage access page")
        }
    }

    // The Google code scanner shows its own camera screen and reads one QR; the app never touches camera frames.
    // `text` is null when the person closed it; `denied` is true when the scanner could not start or the camera was refused.
    @Command
    fun scanPairingCode(invoke: Invoke) {
        val options = GmsBarcodeScannerOptions.Builder().setBarcodeFormats(Barcode.FORMAT_QR_CODE).enableAutoZoom().build()
        GmsBarcodeScanning.getClient(activity, options).startScan()
            .addOnSuccessListener { code -> invoke.resolve(JSObject().put("text", code.rawValue).put("denied", false)) }
            .addOnCanceledListener { invoke.resolve(JSObject().put("text", JSONObject.NULL).put("denied", false)) }
            .addOnFailureListener { invoke.resolve(JSObject().put("text", JSONObject.NULL).put("denied", true)) }
    }

    @Command
    fun openUrl(invoke: Invoke) {
        val args = invoke.parseArgs(UrlArgs::class.java)
        val uri = Uri.parse(args.url)
        if (uri.scheme != "https" && uri.scheme != "http") {
            invoke.reject("only web links open")
            return
        }
        try {
            activity.startActivity(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject("this phone has no browser")
        }
    }

    @Command
    fun openCameraSettings(invoke: Invoke) {
        try {
            val intent = Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:" + activity.packageName)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            activity.startActivity(intent)
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject("this phone has no app settings page")
        }
    }

    @Command
    fun onWifi(invoke: Invoke) {
        val answer = JSObject()
        try {
            val manager = context.getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
            val caps = manager.getNetworkCapabilities(manager.activeNetwork)
            val local = caps != null && (caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) || caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET))
            answer.put("on", local)
        } catch (e: Exception) {
            answer.put("on", true)
        }
        invoke.resolve(answer)
    }

    @Command
    fun openWifiSettings(invoke: Invoke) {
        try {
            activity.startActivity(Intent(Settings.ACTION_WIFI_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject("this phone has no Wi-Fi settings page")
        }
    }

    private var multicast: WifiManager.MulticastLock? = null

    // Android drops multicast packets unless this is held; it is held only while a pairing screen shows or looks for a code.
    @Command
    fun multicastLock(invoke: Invoke) {
        val args = invoke.parseArgs(OnArgs::class.java)
        try {
            if (args.on) {
                if (multicast == null) {
                    val wifi = context.getSystemService(Context.WIFI_SERVICE) as WifiManager
                    multicast = wifi.createMulticastLock("moth-pair").also { it.setReferenceCounted(false); it.acquire() }
                }
            } else {
                multicast?.let { if (it.isHeld) it.release() }
                multicast = null
            }
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject("the multicast lock could not be changed")
        }
    }

    // Only the packages Rust names are read; every other app's events are skipped here and never leave this function.
    @Command
    fun usageEvents(invoke: Invoke) {
        val args = invoke.parseArgs(UsageArgs::class.java)
        background(invoke, "could not read usage") {
            invoke.resolve(JSObject().put("events", rowsToJson(UsageOutbox.query(context, args.packages.toHashSet(), args.since, args.until))))
        }
    }

    @Command
    fun usageTotals(invoke: Invoke) {
        val args = invoke.parseArgs(UsageArgs::class.java)
        background(invoke, "could not read usage totals") {
            val rows = JSArray()
            for ((p, i, ms) in UsageOutbox.totals(context, args.packages.toHashSet(), args.until)) rows.put(JSObject().put("package", p).put("interval", i).put("ms", ms))
            invoke.resolve(JSObject().put("totals", rows))
        }
    }

    @Command
    fun watchPackages(invoke: Invoke) {
        val args = invoke.parseArgs(WatchArgs::class.java)
        background(invoke, "could not schedule the background read") {
            val line = UsageOutbox.watch(context, args.packages.toHashSet(), args.pendingLog)
            invoke.resolve(JSObject().put("log", JSArray().put(line)))
        }
    }

    @Command
    fun outboxEvents(invoke: Invoke) {
        val args = invoke.parseArgs(SinceArgs::class.java)
        background(invoke, "could not read the outbox") {
            invoke.resolve(JSObject().put("events", rowsToJson(UsageOutbox.read(context, args.since))))
        }
    }

    @Command
    fun trimOutbox(invoke: Invoke) {
        val args = invoke.parseArgs(BeforeArgs::class.java)
        background(invoke, "could not trim the outbox") {
            UsageOutbox.trim(context, args.before)
            invoke.resolve()
        }
    }

    @Command
    fun forgetUsage(invoke: Invoke) {
        background(invoke, "could not clear the usage data") {
            UsageOutbox.forget(context)
            invoke.resolve()
        }
    }

    private fun rowsToJson(rows: List<UsageRow>): JSArray {
        val out = JSArray()
        for (r in rows) out.put(JSObject().put("package", r.packageName).put("at", r.at).put("kind", r.kind))
        return out
    }

    @Command
    fun installedApps(invoke: Invoke) {
        background(invoke, "could not list the apps") {
            val pm = context.packageManager
            val launcher = Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER)
            val out = JSArray()
            for (info in pm.queryIntentActivities(launcher, 0)) {
                val pkg = info.activityInfo.packageName
                if (pkg == context.packageName) continue
                val flags = info.activityInfo.applicationInfo
                val game = flags.category == ApplicationInfo.CATEGORY_GAME || (flags.flags and ApplicationInfo.FLAG_IS_GAME) != 0
                out.put(JSObject().put("package", pkg).put("label", info.loadLabel(pm).toString()).put("game", game))
            }
            invoke.resolve(JSObject().put("apps", out))
        }
    }

    // The app's launcher icon centred on a dark 600x900 tile (the cover slot's shape), as a base64 PNG.
    @Command
    fun appIcon(invoke: Invoke) {
        val args = invoke.parseArgs(PackageArgs::class.java)
        background(invoke, "could not read the icon") {
            val icon = try {
                context.packageManager.getApplicationIcon(args.packageName)
            } catch (e: PackageManager.NameNotFoundException) {
                invoke.reject("not installed")
                return@background
            }
            val width = 600
            val height = 900
            val side = 340
            val tile = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
            val canvas = Canvas(tile)
            canvas.drawColor(Color.rgb(20, 18, 28))
            val left = (width - side) / 2
            val top = (height - side) / 2
            val corner = side * 0.22f
            canvas.save()
            val clip = Path()
            clip.addRoundRect(RectF(left.toFloat(), top.toFloat(), (left + side).toFloat(), (top + side).toFloat()), corner, corner, Path.Direction.CW)
            canvas.clipPath(clip)
            icon.setBounds(left, top, left + side, top + side)
            icon.draw(canvas)
            canvas.restore()
            val out = java.io.ByteArrayOutputStream()
            tile.compress(Bitmap.CompressFormat.PNG, 100, out)
            tile.recycle()
            invoke.resolve(JSObject().put("png", Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP)))
        }
    }

    @Command
    fun launchApp(invoke: Invoke) {
        val args = invoke.parseArgs(PackageArgs::class.java)
        val intent = context.packageManager.getLaunchIntentForPackage(args.packageName)
        if (intent == null) {
            invoke.reject("not installed")
            return
        }
        try {
            activity.startActivity(intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject("could not open the app")
        }
    }

    @Command
    fun shareImage(invoke: Invoke) {
        val args = invoke.parseArgs(PathArgs::class.java)
        background(invoke, "could not share") {
            val source = File(args.path).canonicalFile
            val cache = context.cacheDir.canonicalFile
            val allowed = File(cache, "share").canonicalFile
            if (!source.path.startsWith(allowed.path + File.separator) || !source.isFile) {
                invoke.reject("outside the cache")
                return@background
            }
            val shared = File(cache, "share").apply { mkdirs() }
            val copy = File(shared, source.name)
            if (copy.canonicalPath != source.path) source.copyTo(copy, overwrite = true)
            val uri: Uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", copy)
            val send = Intent(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            activity.runOnUiThread {
                try {
                    activity.startActivity(Intent.createChooser(send, null))
                    invoke.resolve()
                } catch (e: Exception) {
                    invoke.reject("could not share")
                }
            }
        }
    }

    // Read-only facts for "Check this device"; no package names and no usage rows leave here.
    @Command
    fun deviceState(invoke: Invoke) {
        background(invoke, "could not read the device state") {
            val out = JSObject()
            out.put("usageAccess", UsageOutbox.hasAccess(context))
            UsageOutbox.oldestUsage(context)?.let { out.put("oldestUsageMs", it) }
            UsageOutbox.lastBackground(context)?.let { out.put("lastBackgroundMs", it) }
            val power = context.getSystemService(Context.POWER_SERVICE) as android.os.PowerManager
            out.put("batteryExempt", power.isIgnoringBatteryOptimizations(context.packageName))
            out.put("notifications", androidx.core.app.NotificationManagerCompat.from(context).areNotificationsEnabled())
            out.put("keystore", keystoreKind())
            out.put("log", JSArray().put("INFO|device|state read"))
            invoke.resolve(out)
        }
    }

    private fun keystoreKind(): String {
        return try {
            val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
            val k = store.getKey(ALIAS, null) as? SecretKey ?: return "none"
            val info = javax.crypto.SecretKeyFactory.getInstance(k.algorithm, "AndroidKeyStore").getKeySpec(k, android.security.keystore.KeyInfo::class.java) as android.security.keystore.KeyInfo
            if (info.isInsideSecureHardware) "hardware" else "software"
        } catch (e: Exception) {
            "unknown"
        }
    }

    @Command
    fun shareFile(invoke: Invoke) {
        val args = invoke.parseArgs(ShareArgs::class.java)
        try {
            val source = File(args.path).canonicalFile
            val cache = context.cacheDir.canonicalFile
            val allowed = File(cache, "share").canonicalFile
            if (!source.path.startsWith(allowed.path + File.separator) || !source.isFile) {
                invoke.reject("outside the cache")
                return
            }
            val uri: Uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", source)
            val send = Intent(Intent.ACTION_SEND).setType(args.mime).putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            activity.startActivity(Intent.createChooser(send, null))
            invoke.resolve()
        } catch (e: Exception) {
            invoke.reject("could not share")
        }
    }

    @Command
    fun installApk(invoke: Invoke) {
        val args = invoke.parseArgs(ShareArgs::class.java)
        background(invoke, "could not open the installer") {
            val source = File(args.path).canonicalFile
            val roots = listOf(context.filesDir.canonicalFile, context.cacheDir.canonicalFile)
            if (roots.none { source.path.startsWith(it.path + File.separator) } || !source.isFile || !source.name.endsWith(".apk")) {
                invoke.reject("outside the app folders")
                return@background
            }
            val folder = File(context.cacheDir, "update").apply { mkdirs() }
            val copy = File(folder, source.name)
            folder.listFiles()?.forEach { if (it.name.endsWith(".apk") && it.name != source.name) it.delete() }
            if (copy.canonicalPath != source.path) source.copyTo(copy, overwrite = true)
            val uri: Uri = FileProvider.getUriForFile(context, "${context.packageName}.fileprovider", copy)
            val view = Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.android.package-archive").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
            activity.runOnUiThread {
                try {
                    activity.startActivity(view)
                    invoke.resolve()
                } catch (e: Exception) {
                    invoke.reject("could not open the installer")
                }
            }
        }
    }

    @Command
    fun sealSecret(invoke: Invoke) {
        val args = invoke.parseArgs(BytesArgs::class.java)
        try {
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(Cipher.ENCRYPT_MODE, key())
            val sealed = cipher.iv + cipher.doFinal(Base64.decode(args.data, Base64.NO_WRAP))
            invoke.resolve(JSObject().put("data", Base64.encodeToString(sealed, Base64.NO_WRAP)))
        } catch (e: Exception) {
            invoke.reject("cannot seal")
        }
    }

    @Command
    fun openSecret(invoke: Invoke) {
        val args = invoke.parseArgs(BytesArgs::class.java)
        try {
            val sealed = Base64.decode(args.data, Base64.NO_WRAP)
            if (sealed.size <= IV_BYTES) {
                invoke.reject("key gone")
                return
            }
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
            val plain = cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES)
            invoke.resolve(JSObject().put("data", Base64.encodeToString(plain, Base64.NO_WRAP)))
        } catch (e: javax.crypto.AEADBadTagException) {
            invoke.reject("key gone")
        } catch (e: android.security.keystore.KeyPermanentlyInvalidatedException) {
            invoke.reject("key gone")
        } catch (e: Exception) {
            invoke.reject("cannot open")
        }
    }

    @Synchronized
    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(spec) }.generateKey()
    }

    companion object {
        private const val ALIAS = "moth_secrets"
        private const val TRANSFORM = "AES/GCM/NoPadding"
        private const val IV_BYTES = 12
        private const val TAG_BITS = 128
    }
}
