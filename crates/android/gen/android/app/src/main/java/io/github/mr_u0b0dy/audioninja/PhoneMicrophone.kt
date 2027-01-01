// SPDX-License-Identifier: Apache-2.0

package io.github.mr_u0b0dy.audioninja

import android.annotation.SuppressLint
import android.app.Activity
import android.media.AudioDeviceInfo
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioRecord
import android.media.AudioRecordingConfiguration
import android.media.AudioTimestamp
import android.media.MediaRecorder
import android.os.Handler
import android.os.Looper
import android.os.Process
import android.util.Log
import android.view.WindowManager
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.concurrent.TimeUnit
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString.Companion.toByteString
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** Nobody has started a measurement by then. */
private const val REST_MS = 90_000L

/** So much is recorded at a time: 20 ms. */
private const val PARTS_PER_SECOND = 50

/** Android keeps this much until it is fetched, so that nothing is lost if the phone is busy. */
private const val BUFFER_SECONDS = 2

/** After the daemon says stop, what it has just played is still on its way through Android. */
private const val PARTS_AFTER_STOP = 15

private const val HEADER_BYTES = 20
private const val NOT_FOUND = 404

/**
 * The phone as the microphone of one calibration: crates/daemon/src/phone_mic.rs is the other side and
 * says what the two tell each other. `listen` connects, the daemon says when to record, and after that
 * one recording it is over.
 *
 * It listens only while someone looks at the app, so the screen stays on meanwhile, and only
 * while the daemon measures. Nothing is kept on the phone. Used on the main thread, except `status`.
 */
class PhoneMicrophone(private val activity: Activity) {
    /** In the words of phone.ts. */
    private enum class State { OFF, ASKING, CONNECTING, READY, RECORDING }

    /** Why it is off. */
    private enum class Why {
        /** All is recorded. */
        DONE,
        REFUSED,
        LOST,

        /** The daemon knows no phones. */
        OLD_DAEMON,
        LEFT,
        UNUSED,

        /** The microphone doesn't work, or is another app's. */
        FAILED,
    }

    @Volatile
    private var state = State.OFF

    @Volatile
    private var why: Why? = null

    /** How often it has ended by itself, so that the page can tell a new end from the last one. */
    @Volatile
    private var ended = 0

    private val main = Handler(Looper.getMainLooper())
    private val audio by lazy { activity.getSystemService(AudioManager::class.java) }
    private var socket: WebSocket? = null
    private var recording: Recording? = null
    private val rest = Runnable { end(Why.UNUSED) }

    fun status(): String = JSONObject()
        .put("state", state.name.lowercase())
        .put("why", why?.name?.lowercase())
        .put("id", phoneId(activity))
        .put("ended", ended)
        .toString()

    /** Android asks someone whether the app may record. `listen` or `refused` comes next. */
    fun asking() {
        end(null)
        state = State.ASKING
    }

    fun refused() = end(Why.REFUSED)

    fun listen() {
        end(null)
        val (address, token) = Remote.of(activity).daemonInUse() ?: return end(Why.LOST)
        state = State.CONNECTING
        activity.window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        main.postDelayed(rest, REST_MS)
        val request = Request.Builder().url("$address/api/v1/calibration/microphone").apply {
            if (token != null) header("Authorization", "Bearer $token")
        }
        socket = Daemon.client.newWebSocket(request.build(), Orders())
    }

    fun stop() = end(null)

    /** The app isn't in front any more, and Android would record silence. */
    fun left() {
        if (state != State.OFF && state != State.ASKING) end(Why.LEFT)
    }

    private fun end(reason: Why?) {
        main.removeCallbacks(rest)
        activity.window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        // First, so that nothing they still say counts.
        val (oldSocket, oldRecording) = socket to recording
        socket = null
        recording = null
        why = reason
        if (reason != null) ended += 1
        state = State.OFF
        oldRecording?.leave()
        // Sends what is on its way first.
        oldSocket?.close(NORMAL, null)
    }

    private inner class Orders : WebSocketListener() {
        /** OkHttp calls from a thread of its own, and still for a moment afterwards. */
        private fun whileCurrent(from: WebSocket, work: () -> Unit) {
            main.post { if (from === socket) work() }
        }

        override fun onOpen(webSocket: WebSocket, response: Response) {
            val hello = JSONObject()
                .put("type", "hello")
                .put("id", phoneId(activity))
                .put("name", phoneName(activity))
            webSocket.send(hello.toString())
        }

        override fun onMessage(webSocket: WebSocket, text: String) {
            val order = try {
                JSONObject(text)
            } catch (_: JSONException) {
                return
            }
            whileCurrent(webSocket) {
                when (order.optString("type")) {
                    "ready" -> if (state == State.CONNECTING) state = State.READY
                    "record" -> record(webSocket, order.optInt("run"), order.optInt("sample_rate"))
                    "stop" -> recording?.finish()
                    "error" -> {
                        Log.w("AudioNinja", "microphone: ${order.optString("message")}")
                        end(Why.LOST)
                    }
                }
            }
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) =
            whileCurrent(webSocket) { end(Why.LOST) }

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            Log.w("AudioNinja", "microphone: $t")
            val isOld = response?.code == NOT_FOUND
            whileCurrent(webSocket) { end(if (isOld) Why.OLD_DAEMON else Why.LOST) }
        }
    }

    private fun record(to: WebSocket, run: Int, rate: Int) {
        if (recording != null || rate <= 0) return
        main.removeCallbacks(rest)
        state = State.RECORDING
        recording = Recording(to, run, rate).also { it.start() }
    }

    /** It has said so to the daemon already. */
    private fun recordingEnded(which: Recording, reason: Why) {
        main.post { if (which === recording) end(reason) }
    }

    /** Fetches what the microphone hears, and sends it on. */
    private inner class Recording(
        private val to: WebSocket,
        private val run: Int,
        private val rate: Int,
    ) : Thread("microphone") {
        @Volatile
        private var isOver = false

        @Volatile
        private var isSilenced = false

        /** -1 until the daemon says stop. */
        @Volatile
        private var partsLeft = -1

        fun finish() {
            if (partsLeft < 0) partsLeft = PARTS_AFTER_STOP
        }

        /** Nobody wants it any more. */
        fun leave() {
            isOver = true
        }

        override fun run() {
            Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
            val isRaw = audio.getProperty(AudioManager.PROPERTY_SUPPORT_AUDIO_SOURCE_UNPROCESSED) == "true"
            val record = open(isRaw) ?: return fail("rate")
            try {
                listenTo(record, isRaw)
            } finally {
                record.release()
            }
        }

        // The page asks before `listen`.
        @SuppressLint("MissingPermission")
        private fun open(isRaw: Boolean): AudioRecord? {
            val format = AudioFormat.Builder()
                .setEncoding(AudioFormat.ENCODING_PCM_FLOAT)
                .setSampleRate(rate)
                .setChannelMask(AudioFormat.CHANNEL_IN_MONO)
                .build()
            // Without one that is raw, speech recognition's is the one that Android keeps
            // automatic levels and noise suppression out of.
            val source = if (isRaw) {
                MediaRecorder.AudioSource.UNPROCESSED
            } else {
                MediaRecorder.AudioSource.VOICE_RECOGNITION
            }
            return try {
                AudioRecord.Builder()
                    .setAudioSource(source)
                    .setAudioFormat(format)
                    .setBufferSizeInBytes(BUFFER_SECONDS * rate * Float.SIZE_BYTES)
                    .build()
            } catch (e: RuntimeException) {
                Log.w("AudioNinja", "no recording at $rate Hz: $e")
                null
            }
        }

        private fun listenTo(record: AudioRecord, isRaw: Boolean) {
            // Not the one of a headset, which is somewhere else and made for speech.
            audio.getDevices(AudioManager.GET_DEVICES_INPUTS)
                .firstOrNull { it.type == AudioDeviceInfo.TYPE_BUILTIN_MIC }
                ?.let(record::setPreferredDevice)
            val others = object : AudioManager.AudioRecordingCallback() {
                override fun onRecordingConfigChanged(configs: List<AudioRecordingConfiguration>) {
                    val ours = configs.find { it.clientAudioSessionId == record.audioSessionId }
                    if (ours?.isClientSilenced == true) isSilenced = true
                }
            }
            record.registerAudioRecordingCallback(activity.mainExecutor, others)
            try {
                record.startRecording()
                if (record.recordingState != AudioRecord.RECORDSTATE_RECORDING) return fail("busy")
                sendAll(record, isRaw)
            } catch (e: IllegalStateException) {
                Log.w("AudioNinja", "recording: $e")
                fail("busy")
            } finally {
                record.unregisterAudioRecordingCallback(others)
            }
        }

        private fun sendAll(record: AudioRecord, isRaw: Boolean) {
            val samples = FloatArray(rate / PARTS_PER_SECOND)
            val heardAt = AudioTimestamp()
            var sent = 0L
            while (!isOver) {
                val count = record.read(samples, 0, samples.size, AudioRecord.READ_BLOCKING)
                if (count < 0) return fail("busy")
                if (isSilenced) return fail("silenced")
                // Android knows which microphone it is only now.
                if (sent == 0L) tell("recording") {
                    put("processed", !isRaw)
                    put("response", responseOf(record))
                }
                if (!to.send(packed(samples, count, sent, timeOf(record, heardAt, sent)))) return
                sent += count
                if (partsLeft == 0) {
                    tell("stopped")
                    return recordingEnded(this, Why.DONE)
                }
                if (partsLeft > 0) partsLeft -= 1
            }
        }

        private fun packed(samples: FloatArray, count: Int, first: Long, timeNs: Long) =
            ByteBuffer.allocate(HEADER_BYTES + count * Float.SIZE_BYTES)
                .order(ByteOrder.LITTLE_ENDIAN)
                .putInt(run)
                .putLong(first)
                .putLong(timeNs)
                .apply { asFloatBuffer().put(samples, 0, count) }
                .array()
                .toByteString()

        /** When sample `first` was heard, by the phone's clock, or -1 if Android doesn't say. */
        private fun timeOf(record: AudioRecord, at: AudioTimestamp, first: Long): Long {
            val answer = record.getTimestamp(at, AudioTimestamp.TIMEBASE_MONOTONIC)
            if (answer != AudioRecord.SUCCESS || at.nanoTime <= 0) return -1
            return at.nanoTime + (first - at.framePosition) * TimeUnit.SECONDS.toNanos(1) / rate
        }

        /** What the phone's maker says of the microphone: pairs of Hz and dB. Many say nothing. */
        private fun responseOf(record: AudioRecord): JSONArray {
            val pairs = JSONArray()
            val inUse = try {
                record.activeMicrophones
            } catch (e: java.io.IOException) {
                Log.i("AudioNinja", "microphones: $e")
                emptyList()
            }
            // Of a mix of several, nobody knows how it hears.
            inUse.singleOrNull()?.frequencyResponse?.forEach {
                pairs.put(JSONArray().put(it.first.toDouble()).put(it.second.toDouble()))
            }
            return pairs
        }

        private fun tell(what: String, more: JSONObject.() -> Unit = {}) {
            to.send(JSONObject().put("type", what).put("run", run).apply(more).toString())
        }

        private fun fail(reason: String) {
            tell("failed") { put("why", reason) }
            recordingEnded(this, Why.FAILED)
        }
    }

    private companion object {
        const val NORMAL = 1000
    }
}
