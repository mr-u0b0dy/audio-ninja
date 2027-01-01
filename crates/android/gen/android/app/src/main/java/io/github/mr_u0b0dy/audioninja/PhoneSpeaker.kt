// SPDX-License-Identifier: Apache-2.0

package io.github.mr_u0b0dy.audioninja

import android.annotation.SuppressLint
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.drawable.Icon
import android.media.AudioAttributes
import android.media.AudioDeviceCallback
import android.media.AudioDeviceInfo
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.net.wifi.WifiManager
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.provider.Settings
import java.util.UUID
import org.json.JSONException
import org.json.JSONObject

private const val CHANNEL = "speaker"
private const val NOTIFICATION = 2
private const val WISH = "wish"
private const val STOP = "stop"

/** After this long without sound the phone is no speaker any more. The controls have the same time. */
private const val REST_MS = 10 * 60_000L
private const val LOOK_MS = 1_000L

/** For good, between two tries to have the sound again after another app. */
private const val TRY_MS = 10_000L

/** A daemon takes no more than a kilobyte with the name in it. */
private const val NAME_LENGTH = 60

/** How the phone plays: as music, for Android and for whoever else wants to be heard. */
val AS_MUSIC: AudioAttributes = AudioAttributes.Builder()
    .setUsage(AudioAttributes.USAGE_MEDIA)
    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
    .build()

/** The same each time, so that a speaker keeps its wiring. It says nothing about the phone. */
fun phoneId(context: Context): String {
    val file = context.getSharedPreferences("speaker", Context.MODE_PRIVATE)
    return file.getString("id", null) ?: "phone-${UUID.randomUUID().toString().take(8)}".also {
        file.edit().putString("id", it).apply()
    }
}

fun phoneName(context: Context): String =
    (Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL)
        .take(NAME_LENGTH)

/**
 * The phone as a speaker of the room: what SpeakerCore plays, for as long as Android and the person
 * let it. It is a foreground service, or Android would stop the sound in the background, and
 * keeps the phone and its Wi-Fi awake meanwhile.
 *
 * It ends when someone says so, when the headphones are unplugged, when another app plays, after
 * ten minutes without sound, and with the app. None of that touches the music in the room.
 *
 * For good (Permanent.kt) none of that ends it. While another app plays it is silent, and comes back
 * afterwards. Should Android end the app, it starts this again.
 */
class PhoneSpeaker : Service() {
    private val main = Handler(Looper.getMainLooper())
    private val audio by lazy { getSystemService(AudioManager::class.java) }
    private val locks = mutableListOf<() -> Unit>()

    /** What it plays, null before it does. */
    private var wish: JSONObject? = null
    private var output = Output.OTHER
    private var isForGood = false
    private var focus: AudioFocusRequest? = null

    /** For good only: the sound is another app's, or Android doesn't give it. */
    @Volatile
    private var isAway = false
    private var hasOpened = false
    private var nextTry = 0L

    /** The text of the notification. */
    private var shown = R.string.waiting
    private var quietSince = 0L
    private var startId = 0
    private val look = Runnable { look() }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
        startId = id
        if (intent?.action == STOP) {
            end(null)
            return START_NOT_STICKY
        }
        // Android has started it again if there is none.
        val text = intent?.getStringExtra(WISH) ?: Permanent.wish(this)
        val next = try {
            JSONObject(text.orEmpty())
        } catch (_: JSONException) {
            JSONObject()
        }
        val isFirst = wish == null
        wish = next
        isForGood = Permanent.isOn(this)
        // Android wants it within seconds, whatever comes of it.
        try {
            startForeground(NOTIFICATION, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
        } catch (why: IllegalStateException) {
            // Only possible if Android has started it again, with the app in the background.
            if (!isForGood) throw why
            Permanent.open(this)
            stopSelf(id)
            return START_NOT_STICKY
        }
        if (isFirst && !begin()) return START_NOT_STICKY
        if (isAway) comeBack() else play()
        return if (isForGood) START_STICKY else START_NOT_STICKY
    }

    /** Swiped away from the recent apps: Tauri ends the app then. For good, Android starts this again. */
    override fun onTaskRemoved(intent: Intent?) {
        if (!isForGood) end(null)
    }

    override fun onDestroy() {
        if (one === this) end(null)
        super.onDestroy()
    }

    /** False if the phone has something else to do, such as a call. */
    private fun begin(): Boolean {
        one = this
        why = null
        failure = null
        if (!takeSound()) {
            if (!isForGood) {
                end(Why.BUSY)
                return false
            }
            isAway = true
        }
        locks += { focus?.let(audio::abandonAudioFocusRequest) }
        stayAwake()
        watchOutputs()
        watchBattery()
        quietSince = SystemClock.elapsedRealtime()
        main.post(look)
        return true
    }

    private fun takeSound(): Boolean {
        val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
            .setAudioAttributes(AS_MUSIC)
            .setOnAudioFocusChangeListener(::focusChanged, main)
            .build()
        focus = request
        return audio.requestAudioFocus(request) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
    }

    private fun play() {
        val problem = SpeakerCore.play(this, complete(wish ?: return).toString())
        when {
            problem == null -> {
                failure = null
                isAway = false
                Permanent.playing(this)
                Remote.of(this).playsHere(true)
            }
            isForGood -> {
                failure = problem
                giveWay()
            }
            else -> end(Why.FAILED, problem)
        }
    }

    /** For good: silent, until `comeBack` has the sound again. */
    private fun giveWay() {
        isAway = true
        nextTry = SystemClock.elapsedRealtime() + TRY_MS
        SpeakerCore.stop()
    }

    private fun comeBack() {
        nextTry = SystemClock.elapsedRealtime() + TRY_MS
        // Taking the sound would stop who has it.
        if (audio.isMusicActive || audio.mode != AudioManager.MODE_NORMAL) return
        if (takeSound()) return play()
        // Android 17 gives none to what started without a window. Once: it may be something else.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.CINNAMON_BUN && !isInFront && !hasOpened) {
            hasOpened = true
            Permanent.open(this)
        }
    }

    // ----- What Android does meanwhile

    /** Quieter for a moment, as for a notification's sound, is Android's own doing. */
    private fun focusChanged(change: Int) {
        when (change) {
            AudioManager.AUDIOFOCUS_GAIN -> SpeakerCore.mute(false)
            // A call, or someone talks to the phone.
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> SpeakerCore.mute(true)
            AudioManager.AUDIOFOCUS_LOSS -> if (isForGood) giveWay() else end(Why.OTHER_APP)
        }
    }

    @SuppressLint("WakelockTimeout") // `look` ends it.
    private fun stayAwake() {
        val awake = getSystemService(PowerManager::class.java)
            .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "AudioNinja:speaker")
        awake.acquire()
        locks += awake::release
        // The newer kind only works while the screen is on. Android 14 takes this for that one.
        @Suppress("DEPRECATION")
        val quick = applicationContext.getSystemService(WifiManager::class.java)
            .createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "AudioNinja:speaker")
        quick.acquire()
        locks += quick::release
    }

    private fun watchOutputs() {
        // Headphones that are unplugged must not become a loud phone. A speaker for good is meant to
        // be heard, and its Bluetooth speaker may come back.
        val unplugged = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                if (!isForGood) end(Why.UNPLUGGED)
            }
        }
        registerReceiver(unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
        locks += { unregisterReceiver(unplugged) }
        val changes = object : AudioDeviceCallback() {
            override fun onAudioDevicesAdded(devices: Array<AudioDeviceInfo>) = outputsChanged()

            override fun onAudioDevicesRemoved(devices: Array<AudioDeviceInfo>) = outputsChanged()
        }
        output = Output.now(audio)
        audio.registerAudioDeviceCallback(changes, main)
        locks += { audio.unregisterAudioDeviceCallback(changes) }
    }

    /** The app in the room says how full the phone is, and warns before it is empty. */
    private fun watchBattery() {
        val changes = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                val level = intent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
                val full = intent.getIntExtra(BatteryManager.EXTRA_SCALE, 100)
                // A box under the television has none, and Android makes one up.
                val isThere = intent.getBooleanExtra(BatteryManager.EXTRA_PRESENT, true)
                val status = intent.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
                val isCharging = status == BatteryManager.BATTERY_STATUS_CHARGING ||
                    status == BatteryManager.BATTERY_STATUS_FULL
                val percent = if (isThere && level >= 0 && full > 0) level * 100 / full else -1
                SpeakerCore.battery(percent, isCharging)
            }
        }
        // Android has kept the last one, and sends it at once.
        registerReceiver(changes, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
        locks += { unregisterReceiver(changes) }
    }

    private fun outputsChanged() {
        val now = Output.now(audio)
        if (now == output) return
        output = now
        SpeakerCore.outputChanged(now == Output.BLUETOOTH, wish?.optInt("latency_ms", -1) ?: -1)
    }

    private fun look() {
        val state = core().optString("state")
        val now = SystemClock.elapsedRealtime()
        if (state == "playing") quietSince = now
        if (!isForGood && now - quietSince >= REST_MS) return end(Why.QUIET)
        if (isAway && now >= nextTry) comeBack()
        val text = when {
            isAway -> R.string.away
            state == "playing" -> R.string.in_time
            else -> R.string.waiting
        }
        if (text != shown) {
            shown = text
            getSystemService(NotificationManager::class.java).notify(NOTIFICATION, notification())
        }
        main.postDelayed(look, LOOK_MS)
    }

    private fun end(reason: Why?, problem: String? = null) {
        why = reason
        failure = problem
        ended += 1
        one = null
        wish = null
        isAway = false
        shown = R.string.waiting
        SpeakerCore.stop()
        main.removeCallbacks(look)
        locks.asReversed().forEach { it() }
        locks.clear()
        Remote.of(this).playsHere(false)
        stopForeground(STOP_FOREGROUND_REMOVE)
        // Not if someone has just started it again.
        stopSelf(startId)
    }

    // ----- What it says

    /** With what only the phone knows. */
    private fun complete(wish: JSONObject) = JSONObject(wish.toString())
        .put("id", phoneId(this))
        .put("name", wish.optString("name").ifEmpty { phoneName(this) })
        .put("bluetooth", output == Output.BLUETOOTH)

    private fun core() = try {
        JSONObject(SpeakerCore.status())
    } catch (_: JSONException) {
        JSONObject()
    }

    private fun notification(): Notification {
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(
                CHANNEL,
                getString(R.string.speaker),
                NotificationManager.IMPORTANCE_LOW,
            ).apply { setShowBadge(false) },
        )
        val stop = Notification.Action.Builder(
            Icon.createWithResource(this, R.drawable.ic_stop),
            getString(R.string.stop),
            PendingIntent.getService(
                this,
                0,
                Intent(this, PhoneSpeaker::class.java).setAction(STOP),
                PendingIntent.FLAG_IMMUTABLE,
            ),
        ).build()
        val title = when (wish?.optString("mode")) {
            "binaural" -> getString(R.string.as_headphones)
            "stereo_zone" -> getString(R.string.as_stereo)
            else -> getString(R.string.as_speaker, wish?.optString("speaker").orEmpty())
        }
        return Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle(title)
            .setContentText(getString(shown))
            .setContentIntent(Remote.of(this).openApp())
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setCategory(Notification.CATEGORY_SERVICE)
            .setShowWhen(false)
            .setOngoing(true)
            .apply {
                // For good, one leaves it in the app, and not by mistake.
                if (!isForGood) addAction(stop)
                // Not ten seconds later.
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                    setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
                }
            }
            .build()
    }

    /** Why it ended by itself, in the words of phone.ts. */
    private enum class Why { UNPLUGGED, OTHER_APP, QUIET, BUSY, FAILED }

    /** Where Android plays music now. */
    private enum class Output {
        BLUETOOTH,
        HEADPHONES,
        PHONE,
        OTHER,
        ;

        companion object {
            private val KINDS = mapOf(
                AudioDeviceInfo.TYPE_BLUETOOTH_A2DP to BLUETOOTH,
                AudioDeviceInfo.TYPE_BLE_HEADSET to BLUETOOTH,
                AudioDeviceInfo.TYPE_BLE_SPEAKER to BLUETOOTH,
                AudioDeviceInfo.TYPE_BLE_BROADCAST to BLUETOOTH,
                AudioDeviceInfo.TYPE_HEARING_AID to BLUETOOTH,
                AudioDeviceInfo.TYPE_WIRED_HEADPHONES to HEADPHONES,
                AudioDeviceInfo.TYPE_WIRED_HEADSET to HEADPHONES,
                AudioDeviceInfo.TYPE_USB_HEADSET to HEADPHONES,
                AudioDeviceInfo.TYPE_BUILTIN_SPEAKER to PHONE,
            )

            fun now(audio: AudioManager): Output {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    val used = audio.getAudioDevicesForAttributes(AS_MUSIC)
                    return used.firstNotNullOfOrNull { KINDS[it.type] } ?: OTHER
                }
                // Older ones only say what there is. What was connected last plays, and nobody says
                // which that is: take the one that is late for it, so that it isn't too late.
                val there = audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS).map { KINDS[it.type] }
                return listOf(BLUETOOTH, HEADPHONES, PHONE).firstOrNull { it in there } ?: OTHER
            }
        }
    }

    companion object {
        /** The one that runs. */
        @SuppressLint("StaticFieldLeak") // Until it ends.
        @Volatile
        private var one: PhoneSpeaker? = null

        @Volatile
        private var why: Why? = null

        @Volatile
        private var failure: String? = null

        /** Whether the app is to be seen. */
        private var isInFront = false

        /** How often, so that the page can tell a new end from the last one. */
        @Volatile
        private var ended = 0

        /** False if the app has just left the front, from where alone Android allows it. */
        fun start(context: Context, wish: String): Boolean = try {
            context.startForegroundService(
                Intent(context, PhoneSpeaker::class.java).putExtra(WISH, wish),
            )
            true
        } catch (_: IllegalStateException) {
            false
        }

        fun stop() {
            one?.end(null)
        }

        /** For good: what the window does for it, from where Android allows everything. */
        fun inFront(context: Context) {
            isInFront = true
            val wish = Permanent.wish(context) ?: return
            if (one?.isAway != false) start(context, wish)
        }

        fun left() {
            isInFront = false
        }

        /** SpeakerCore had to end. */
        fun again() {
            one?.run { if (!isAway) play() }
        }

        /** What the page shows, which asks on a thread of its own: how SpeakerCore does, and what only Android knows. */
        fun status(): String {
            val running = one ?: return JSONObject()
                .put("state", "off")
                .put("why", why?.name?.lowercase())
                .put("error", failure)
                .put("ended", ended)
                .toString()
            return running.core()
                .apply { if (running.isAway) put("state", "away").put("error", failure) }
                .put("mode", running.wish?.optString("mode"))
                .put("output", running.output.name.lowercase())
                .put("ended", ended)
                .toString()
        }
    }
}
