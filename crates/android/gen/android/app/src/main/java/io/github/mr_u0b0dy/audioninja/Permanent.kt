// SPDX-License-Identifier: Apache-2.0

package io.github.mr_u0b0dy.audioninja

import android.annotation.SuppressLint
import android.app.KeyguardManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.ActivityNotFoundException
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.PowerManager
import android.provider.Settings
import org.json.JSONException
import org.json.JSONObject

private const val CHANNEL = "permanent"
private const val NOTIFICATION = 3
private const val WISH = "permanent"

/**
 * A spare phone that is a speaker for good: what it plays is kept here, until someone leaves that
 * in the app. PhoneSpeaker.kt plays it, and this starts it again after a restart of the phone or an
 * update of the app.
 *
 * How depends on Android. Up to 14, the service may start by itself. From 15 on it may not after a
 * restart of the phone, and from 17 on it would be silent: only what started while the app was to
 * be seen may play. So the app opens there, and its window starts the service. Android lets an app
 * open itself that may be shown on top of others, and someone has to allow that.
 * https://developer.android.com/about/versions/17/changes/bg-audio
 *
 * Where that isn't allowed, a notification asks for a tap, which starts it too.
 */
object Permanent {
    /** What to play, as `PhoneSpeaker` takes it, or null. It has no code of a daemon in it. */
    fun wish(context: Context): String? = file(context).getString(WISH, null)

    fun isOn(context: Context) = wish(context) != null

    fun enter(context: Context, wish: String) {
        file(context).edit().putString(WISH, wish).commit()
    }

    fun leave(context: Context) {
        file(context).edit().remove(WISH).commit()
        PhoneSpeaker.stop()
        notices(context).cancel(NOTIFICATION)
    }

    /** With no window of the app there, as after a restart. */
    fun start(context: Context) {
        val wish = wish(context) ?: return
        val mayStart = Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM
        if (mayStart && PhoneSpeaker.start(context, wish)) return
        open(context)
    }

    /**
     * Opens the app, whose window starts it. The notification is for when Android doesn't let it,
     * which it doesn't say. It goes as soon as the phone plays.
     */
    fun open(context: Context) {
        notices(context).createNotificationChannel(
            NotificationChannel(
                CHANNEL,
                context.getString(R.string.speaker_waits),
                NotificationManager.IMPORTANCE_DEFAULT,
            ),
        )
        val notice = Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(context.getString(R.string.tap_to_play))
            .setContentText(context.getString(R.string.tap_to_play_why))
            .setContentIntent(Remote.of(context).openApp())
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setShowWhen(false)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .build()
        notices(context).notify(NOTIFICATION, notice)
        if (mayOpen(context)) context.startActivity(Remote.of(context).appIntent())
    }

    fun playing(context: Context) = notices(context).cancel(NOTIFICATION)

    // ----- What someone should allow or change for it, for the page

    /** `PhoneStay` in phone.ts. */
    fun status(context: Context): String {
        val wish = wish(context)
        val now = try {
            JSONObject(wish.orEmpty())
        } catch (_: JSONException) {
            JSONObject()
        }
        return JSONObject()
            .put("on", wish != null)
            .put("name", now.optString("name").ifEmpty { phoneName(context) })
            .put("mode", now.optString("mode").ifEmpty { null })
            .put("speaker", now.optString("speaker").ifEmpty { null })
            .put("runs_in_the_dark", runsInTheDark(context))
            .put("starts_by_itself", startsByItself(context))
            .put("locked", context.getSystemService(KeyguardManager::class.java).isDeviceSecure)
            .put("charging", isPluggedIn(context))
            .toString()
    }

    /** Otherwise Android cuts the network and lets the phone sleep, lying still without a charger. */
    private fun runsInTheDark(context: Context) =
        context.getSystemService(PowerManager::class.java).isIgnoringBatteryOptimizations(context.packageName)

    private fun isPluggedIn(context: Context): Boolean {
        // Android keeps the last one, and answers with it.
        val battery = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        return battery?.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0
    }

    private fun startsByItself(context: Context) =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.VANILLA_ICE_CREAM || mayOpen(context)

    private fun mayOpen(context: Context) = Settings.canDrawOverlays(context)

    /** Android asks. */
    @SuppressLint("BatteryLife") // Playing in the dark is all that a permanent speaker is for.
    fun allowInTheDark(context: Context) = show(
        context,
        Settings.ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS,
        Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS,
    )

    /** Android's settings have a switch for it. */
    fun allowOpening(context: Context) =
        show(context, Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Settings.ACTION_SETTINGS)

    private fun show(context: Context, page: String, otherwise: String) {
        try {
            context.startActivity(Intent(page, Uri.fromParts("package", context.packageName, null)))
        } catch (_: ActivityNotFoundException) {
            // Some tablets and television boxes lack the first.
            context.startActivity(Intent(otherwise))
        }
    }

    private fun file(context: Context) = context.getSharedPreferences("speaker", Context.MODE_PRIVATE)

    private fun notices(context: Context) = context.getSystemService(NotificationManager::class.java)
}

/** The phone has started, or a newer version of the app has taken the place of this one. */
class Restarted : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val why = intent.action
        if (why == Intent.ACTION_BOOT_COMPLETED || why == Intent.ACTION_MY_PACKAGE_REPLACED) {
            Permanent.start(context)
        }
    }
}
