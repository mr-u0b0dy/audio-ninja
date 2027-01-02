// SPDX-License-Identifier: Apache-2.0

package io.github.mr_u0b0dy.audioninja

import android.annotation.SuppressLint
import android.app.Activity
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadata
import android.media.VolumeProvider
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.net.ConnectivityManager
import android.net.Network
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import kotlin.math.abs
import kotlin.math.roundToInt
import org.json.JSONException
import org.json.JSONObject

/** Where the page keeps the daemon in use: crates/gui/ui/src/api/connection.ts. */
const val DAEMON_IN_USE = "audio-ninja.daemon"

/** After this long without sound the controls go away. Media apps have the same ten minutes. */
private const val REST_MS = 10 * 60_000L

/** Between two tracks nothing may be loaded for a moment. After this, nothing is. */
private const val EMPTY_MS = 10_000L

/** A gap in the Wi-Fi shorter than this doesn't show. */
private const val GAP_MS = 5_000L

/** Off by more than this, the progress bar is put right. */
private const val DRIFT_MS = 1_000L

/** The volume keys go from silent to 0 dB in steps of 2 dB, along the page's slider (nowPlaying.ts). */
private const val VOLUME_STEPS = 30
private const val STEP_DB = 2
private const val SILENT_DB = -80

/** After the last change is answered, how long until the volume follows the daemon again. */
private const val SETTLE_MS = 500L

/** Covers are shown small, and one can have 5000 pixels a side. */
private const val COVER_PIXELS = 640

/**
 * What the daemon plays, as Android's media session: the lock screen, the notification
 * (Controls.kt) and the volume keys use it. The sound is the daemon's, so
 * the session has "remote" volume, and this never touches the phone's own audio.
 *
 * Unless the phone is a speaker itself (PhoneSpeaker.kt). Then the volume keys are for the
 * phone's own volume, as with any music on it, and Android gives the session the buttons of
 * headphones too: play, pause and skip are for the whole room, wherever they are pressed.
 *
 * There is one for the app, which the window and the notification's service share. It is
 * connected while the window is in front, while the phone is a speaker, and while the controls are
 * up and either something plays or the screen is on. Used on the main thread.
 */
class Remote private constructor(private val context: Context) : Daemon.Listener {
    /** What the controls show. */
    data class Playing(
        val title: String,
        val from: String,
        val album: String?,
        val cover: String?,
        val isPlaying: Boolean,
        val canGoBack: Boolean,
        val canGoOn: Boolean,
    )

    var playing: Playing? = null
        private set
    var cover: Bitmap? = null
        private set
    val session = MediaSession(context, "Audio Ninja")

    private val main = Handler(Looper.getMainLooper())
    private val vault = Vault(context)
    private var daemon: Daemon? = null
    private var isRefused = false

    /** The daemon's state, by topic. */
    private val topics = mutableMapOf<String, JSONObject>()
    private var place = Place()

    /** The app while it is in front. */
    private var window: Activity? = null

    /** Null while there are no controls. */
    private var controls: Controls? = null
    private var isStarting = false
    private var playsHere = false

    /** Swiped away: they come back when the app is opened again. */
    private var isDismissed = false
    private var isScreenOn = context.getSystemService(PowerManager::class.java).isInteractive

    /** Since when nothing plays, or the daemon is away; null while something does. */
    private var quietSince: Long? = null
    private var lostSince: Long? = null
    private val look = Runnable { update() }

    private val volume = object :
        VolumeProvider(VOLUME_CONTROL_ABSOLUTE, VOLUME_STEPS, 0) {
        override fun onAdjustVolume(direction: Int) {
            // Each press ends with a 0.
            if (abs(direction) == 1) changeVolume(currentVolume + direction)
        }

        override fun onSetVolumeTo(volume: Int) = changeVolume(volume)
    }

    /** What was asked for, until the daemon is there. */
    private var wantedVolume: Int? = null
    private var isSendingVolume = false
    private val settled = Runnable {
        wantedVolume = null
        showVolume()
    }

    init {
        session.setPlaybackToRemote(volume)
        session.setSessionActivity(openApp())
        session.setCallback(
            object : MediaSession.Callback() {
                override fun onPlay() = play()

                override fun onPause() = pause()

                override fun onStop() = pause()

                override fun onSkipToNext() = skip("next")

                override fun onSkipToPrevious() = skip("previous")

                override fun onSeekTo(pos: Long) = seek(pos)
            },
            main,
        )
        watchPhone()
    }

    // ----- What the window and the service tell

    fun inFront(activity: Activity) {
        window = activity
        isDismissed = false
        daemonChanged()
        update()
    }

    fun left(activity: Activity) {
        if (window !== activity) return
        activity.mediaController = null
        window = null
        update()
    }

    /** The page has kept another daemon, or a new code for this one. */
    fun daemonChanged() {
        val (address, token) = daemonInUse() ?: return
        if (daemon?.address == address && daemon?.token == token && !isRefused) return
        // Its sound comes from the old one.
        if (daemon != null && daemon?.address != address) PhoneSpeaker.stop()
        daemon?.disconnect()
        daemon = Daemon(address, token, this)
        isRefused = false
        topics.clear()
        place = Place()
        wantedVolume = null
        isSendingVolume = false
        update()
    }

    fun started(service: Controls) {
        controls = service
        isStarting = false
        update()
    }

    fun stopped(service: Controls) {
        if (controls !== service) return
        controls = null
        update()
    }

    /** The phone is a speaker now, or no longer. */
    fun playsHere(here: Boolean) {
        if (here == playsHere) return
        playsHere = here
        if (here) session.setPlaybackToLocal(AS_MUSIC) else session.setPlaybackToRemote(volume)
        if (here) isDismissed = false
        update()
    }

    fun dismissed() {
        isDismissed = true
        controls?.end()
    }

    // ----- What someone presses. It needs no connection: that may rest while the screen is off.

    fun play() {
        val path = if (playing == null) "/queue/play" else "/transport/play"
        daemon?.post(path)
    }

    fun pause() {
        daemon?.post("/transport/pause")
    }

    fun skip(to: String) {
        daemon?.post("/queue/$to")
    }

    private fun seek(ms: Long) {
        val rate = place.rate
        if (rate > 0) {
            daemon?.post("/transport/seek", JSONObject().put("position", ms * rate / 1000))
        }
    }

    private fun changeVolume(to: Int) {
        // Not known yet: a step from there could be loud.
        if (daemonVolume() == null) return
        wantedVolume = to.coerceIn(0, VOLUME_STEPS)
        showVolume()
        main.removeCallbacks(settled)
        if (!isSendingVolume) sendVolume()
    }

    /** One change at a time, the newest next: a held key makes many. */
    private fun sendVolume() {
        val daemon = daemon ?: return
        isSendingVolume = true
        // `POST /processing` replaces all settings, so with those of this moment.
        daemon.get("/processing") { settings ->
            if (daemon !== this.daemon) return@get
            val wanted = wantedVolume
            if (settings == null || wanted == null) return@get volumeSent()
            settings.put("volume_db", if (wanted == 0) SILENT_DB else (wanted - VOLUME_STEPS) * STEP_DB)
            daemon.post("/processing", settings) {
                if (daemon !== this.daemon) return@post
                // With the screen off there may be no event that says so.
                if (it != null) topics["config"]?.put("processing", settings)
                if (it != null && wanted != wantedVolume) sendVolume() else volumeSent()
            }
        }
    }

    private fun volumeSent() {
        isSendingVolume = false
        main.postDelayed(settled, SETTLE_MS)
    }

    private fun daemonVolume(): Int? {
        val db = topics["config"]?.optJSONObject("processing")?.optDouble("volume_db") ?: return null
        if (db.isNaN()) return null
        return (VOLUME_STEPS + db / STEP_DB).roundToInt().coerceIn(0, VOLUME_STEPS)
    }

    private fun showVolume() {
        val now = wantedVolume ?: daemonVolume() ?: return
        if (volume.currentVolume != now) volume.currentVolume = now
    }

    // ----- What the daemon tells

    override fun onLive() = update()

    override fun onLost() = update()

    override fun onRefused() {
        isRefused = true
        update()
    }

    override fun onEvent(topic: String, data: JSONObject) {
        when (topic) {
            "position" -> movedTo(data)
            "transport", "now_playing", "queue" -> {
                topics[topic] = data
                if (topic == "transport") place = Place(data)
                update()
            }
            "config" -> {
                topics[topic] = data
                showVolume()
                update()
            }
        }
    }

    private fun movedTo(data: JSONObject) {
        val next = Place(data)
        val isOff = abs(next.now() - place.now()) > DRIFT_MS || next.length != place.length
        if (isOff || next.isPlaying != place.isPlaying) {
            place = next
            update()
        }
    }

    // ----- What follows from all that

    private fun update() {
        val now = SystemClock.elapsedRealtime()
        playing = readPlaying()
        val hasSound = playing?.isPlaying == true
        val isLive = daemon?.isLive == true

        // The clock that ends the controls rests while the app is in front, and while the phone is a
        // speaker, which has one of its own.
        val isQuiet = window == null && !playsHere && !(hasSound && isLive)
        quietSince = if (isQuiet) quietSince ?: now else null
        val restMs = if (playing == null && isLive) EMPTY_MS else REST_MS
        val isOver = quietSince?.let { now - it >= restMs } ?: false

        // A speaker has them from the start: the music may begin when the app has left the front.
        val isWanted = playsHere || hasSound && isLive
        if (controls == null && !isStarting && !isDismissed && window != null && isWanted) {
            // Only possible from the front: Android starts none for an app in the background.
            isStarting = Controls.start(context)
        }
        if (daemon == null || isRefused || isOver) {
            controls?.end()
            controls = null
        }
        val isUp = controls != null || isStarting
        if (session.isActive != isUp) session.isActive = isUp

        val isConnecting = follow(isUp, hasSound)
        lostSince = if (isConnecting && !isLive) lostSince ?: now else null
        window?.run {
            // Then the volume keys are for the daemon, also while nothing plays.
            val session = session.controller.takeIf { isLive && daemonVolume() != null }
            if (mediaController?.sessionToken != session?.sessionToken) mediaController = session
        }
        showMetadata()
        showState()
        controls?.show()

        main.removeCallbacks(look)
        val next = listOfNotNull(
            quietSince?.takeIf { isUp }?.plus(restMs),
            lostSince?.takeIf { isUp }?.plus(GAP_MS)?.takeIf { it > now },
        ).minOrNull()
        if (next != null) main.postDelayed(look, maxOf(next - now, 0))
    }

    /** Connects, or rests; whether it should be connected. */
    private fun follow(isUp: Boolean, hasSound: Boolean): Boolean {
        val daemon = daemon
        if (daemon == null || isRefused) return false
        if (window == null && !(isUp && (hasSound || isScreenOn || playsHere))) {
            daemon.disconnect()
            return false
        }
        // The position comes four times a second. With the screen off nobody sees it.
        val always = listOf("transport", "now_playing", "queue", "config")
        daemon.follow(if (isScreenOn) always + "position" else always)
        return true
    }

    private fun readPlaying(): Playing? {
        val now = topics["now_playing"] ?: return null
        val title = now.text("title") ?: return null
        val queue = topics["queue"]
        val items = queue?.optJSONArray("items")?.length() ?: 0
        val at = queue?.optInt("current_index", -1) ?: -1
        val album = now.text("album")
        val source = when (now.text("kind")) {
            "stream" -> R.string.from_stream
            "input" -> R.string.from_input
            "receiver" -> R.string.from_receiver
            else -> R.string.from_file
        }
        return Playing(
            title = title,
            from = now.text("artist") ?: album ?: context.getString(source),
            album = album,
            cover = now.optJSONObject("artwork")?.text("id"),
            isPlaying = topics["transport"]?.text("transport_state") == "Playing",
            // As the page has it (usePlayer.ts).
            canGoBack = items > 0 && at >= 0,
            canGoOn = items > at + 1 || items > 0 && queue?.text("repeat") == "all",
        )
    }

    private var shownMetadata: List<Any?>? = null
    private var coverOf: String? = null

    private fun showMetadata() {
        val playing = playing
        if (playing?.cover != coverOf) {
            coverOf = playing?.cover
            cover = null
            fetchCover()
        }
        val shown = playing?.run { listOf(title, from, album, cover, this@Remote.cover, place.length) }
        if (shown == shownMetadata) return
        shownMetadata = shown
        session.setMetadata(
            playing?.run {
                MediaMetadata.Builder()
                    .putString(MediaMetadata.METADATA_KEY_TITLE, title)
                    .putString(MediaMetadata.METADATA_KEY_ARTIST, from)
                    .putString(MediaMetadata.METADATA_KEY_ALBUM, album)
                    .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, this@Remote.cover)
                    // Without an end, such as a station, there is no progress bar.
                    .putLong(MediaMetadata.METADATA_KEY_DURATION, place.length ?: -1)
                    .build()
            },
        )
    }

    private fun fetchCover() {
        val id = coverOf ?: return
        val daemon = daemon ?: return
        daemon.getBytes("/now-playing/artwork?id=$id", ::readPicture) { picture ->
            if (picture != null && id == coverOf && daemon === this.daemon) {
                cover = picture
                update()
            }
        }
    }

    private fun readPicture(bytes: ByteArray): Bitmap? {
        val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
        options.inJustDecodeBounds = false
        options.inSampleSize = maxOf(options.outWidth, options.outHeight) / COVER_PIXELS
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
    }

    private fun showState() {
        val playing = playing
        val isAway = lostSince?.let { SystemClock.elapsedRealtime() - it >= GAP_MS } ?: false
        val state = when {
            playing == null -> PlaybackState.STATE_NONE
            !playing.isPlaying -> PlaybackState.STATE_PAUSED
            isAway -> PlaybackState.STATE_CONNECTING
            else -> PlaybackState.STATE_PLAYING
        }
        var actions = PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
            PlaybackState.ACTION_PLAY_PAUSE
        if (playing?.canGoBack == true) actions = actions or PlaybackState.ACTION_SKIP_TO_PREVIOUS
        if (playing?.canGoOn == true) actions = actions or PlaybackState.ACTION_SKIP_TO_NEXT
        if (place.length != null) actions = actions or PlaybackState.ACTION_SEEK_TO
        val speed = if (state == PlaybackState.STATE_PLAYING) 1f else 0f
        session.setPlaybackState(
            PlaybackState.Builder().setActions(actions).setState(state, place.now(), speed).build(),
        )
    }

    fun openApp(): PendingIntent = PendingIntent.getActivity(
        context,
        0,
        appIntent(),
        PendingIntent.FLAG_IMMUTABLE,
    )

    /** As the launcher does, which brings back the window there is. */
    fun appIntent(): Intent = Intent(context, MainActivity::class.java)
        .setAction(Intent.ACTION_MAIN)
        .addCategory(Intent.CATEGORY_LAUNCHER)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)

    fun daemonInUse(): Pair<String, String?>? = try {
        vault.get(DAEMON_IN_USE)?.let(::JSONObject)?.run {
            text("address")?.let { it to text("token") }
        }
    } catch (_: JSONException) {
        null
    }

    /** The screen, and the network coming back. */
    private fun watchPhone() {
        val screen = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                isScreenOn = intent.action == Intent.ACTION_SCREEN_ON
                if (isScreenOn) daemon?.retryNow()
                update()
            }
        }
        val changes = IntentFilter(Intent.ACTION_SCREEN_ON).apply { addAction(Intent.ACTION_SCREEN_OFF) }
        context.registerReceiver(screen, changes)
        context.getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(
            object : ConnectivityManager.NetworkCallback() {
                override fun onAvailable(network: Network) {
                    daemon?.retryNow()
                }
            },
            main,
        )
    }

    /** Where in the track, as of an event. */
    private class Place(data: JSONObject = JSONObject()) {
        val rate = data.optLong("sample_rate")
        val isPlaying = data.text("transport_state") == "Playing"

        /** In ms; null for what has no end. */
        val length = ms(data.optLong("total_samples")).takeIf { it > 0 }
        private val position = ms(data.optLong("position"))
        private val since = SystemClock.elapsedRealtime()

        fun now(): Long {
            val moved = if (isPlaying) SystemClock.elapsedRealtime() - since else 0
            return minOf(position + moved, length ?: Long.MAX_VALUE)
        }

        private fun ms(frames: Long) = if (rate > 0) frames * 1000 / rate else 0
    }

    companion object {
        // Holds the app's context, which lives as long as the app.
        @SuppressLint("StaticFieldLeak")
        private var one: Remote? = null

        fun of(context: Context): Remote =
            one ?: Remote(context.applicationContext).also { one = it }
    }
}

/** Android's `optString` makes the word "null" of a null. */
private fun JSONObject.text(name: String): String? =
    if (isNull(name)) null else optString(name).ifEmpty { null }
