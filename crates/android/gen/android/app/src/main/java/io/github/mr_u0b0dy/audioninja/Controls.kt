// SPDX-License-Identifier: Apache-2.0

package io.github.mr_u0b0dy.audioninja

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.drawable.Icon
import android.os.Build
import android.os.IBinder

private const val CHANNEL = "playing"
private const val NOTIFICATION = 1

/**
 * The notification with the controls, which Android also shows on the lock screen and in the quick
 * settings. It is a foreground service, or Android would stop the app in the background, and of
 * the kind for a connected device: what it controls isn't the phone. Remote.kt says when.
 */
class Controls : Service() {
    private val remote by lazy { Remote.of(this) }
    private var shown: Pair<Remote.Playing?, Bitmap?>? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
        when (intent?.action) {
            PLAY -> remote.play()
            PAUSE -> remote.pause()
            NEXT -> remote.skip("next")
            PREVIOUS -> remote.skip("previous")
            CLOSE -> remote.dismissed()
            else -> {
                // Android wants it within seconds, whatever has happened meanwhile.
                shown = remote.playing to remote.cover
                startForeground()
                remote.started(this)
            }
        }
        return START_NOT_STICKY
    }

    private fun startForeground() {
        startForeground(
            NOTIFICATION,
            notification(),
            ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE,
        )
    }

    /** What Remote has now, if it differs. */
    fun show() {
        val next = remote.playing to remote.cover
        if (next == shown) return
        shown = next
        getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification())
    }

    fun end() {
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    /** Swiped away from the recent apps: Tauri ends the app then. */
    override fun onTaskRemoved(intent: Intent?) = end()

    override fun onDestroy() {
        remote.stopped(this)
        super.onDestroy()
    }

    private fun notification(): Notification {
        val playing = remote.playing
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(
                CHANNEL,
                getString(R.string.controls),
                NotificationManager.IMPORTANCE_LOW,
            ).apply { setShowBadge(false) },
        )
        // Android 13 and newer take the buttons from the session instead.
        val buttons = listOfNotNull(
            button(R.drawable.ic_previous, R.string.previous, PREVIOUS).takeIf { playing?.canGoBack == true },
            if (playing?.isPlaying == true) {
                button(R.drawable.ic_pause, R.string.pause, PAUSE)
            } else {
                button(R.drawable.ic_play, R.string.play, PLAY)
            },
            button(R.drawable.ic_next, R.string.next, NEXT).takeIf { playing?.canGoOn == true },
        )
        val style = Notification.MediaStyle()
            .setMediaSession(remote.session.sessionToken)
            .setShowActionsInCompactView(*buttons.indices.toList().toIntArray())
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(playing?.title ?: getString(R.string.nothing_playing))
            .setContentText(playing?.from)
            .setLargeIcon(remote.cover)
            .setContentIntent(remote.openApp())
            .setDeleteIntent(press(CLOSE))
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setCategory(Notification.CATEGORY_TRANSPORT)
            .setShowWhen(false)
            .setOngoing(playing?.isPlaying == true)
            .setActions(*buttons.toTypedArray())
            .setStyle(style)
            .apply {
                // Not ten seconds later.
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
                }
            }
            .build()
    }

    private fun button(icon: Int, name: Int, action: String): Notification.Action =
        Notification.Action.Builder(Icon.createWithResource(this, icon), getString(name), press(action))
            .build()

    private fun press(action: String): PendingIntent = PendingIntent.getService(
        this,
        0,
        Intent(this, Controls::class.java).setAction(action),
        PendingIntent.FLAG_IMMUTABLE,
    )

    companion object {
        private const val PLAY = "play"
        private const val PAUSE = "pause"
        private const val NEXT = "next"
        private const val PREVIOUS = "previous"
        private const val CLOSE = "close"

        /** False if the app has just left the front, from where alone Android allows it. */
        fun start(context: Context): Boolean = try {
            context.startForegroundService(Intent(context, Controls::class.java))
            true
        } catch (_: IllegalStateException) {
            false
        }
    }
}
