// SPDX-License-Identifier: Apache-2.0

package io.github.mr_u0b0dy.audioninja

import android.os.Handler
import android.os.Looper
import android.util.Log
import java.io.IOException
import java.util.concurrent.TimeUnit
import okhttp3.Call
import okhttp3.Callback
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import org.json.JSONArray
import org.json.JSONException
import org.json.JSONObject

/** The daemon sends something at least every 15 s; this much silence means it is gone. */
private const val SILENCE_LIMIT_MS = 45_000L
private const val FIRST_RETRY_MS = 1_000L
private const val MAX_RETRY_MS = 30_000L
private const val UNAUTHORIZED = 401

/**
 * One daemon on the network, for what runs without the page (crates/gui/ui/src/api/ is the page's
 * side): its live events (docs-site/src/content/docs/api/events.md), and calls to its API. Used on
 * the main thread, where every answer arrives too.
 */
class Daemon(val address: String, val token: String?, private val listener: Listener) {
    interface Listener {
        fun onLive()

        /** The state of a topic: all of them after `onLive`, then each change. */
        fun onEvent(topic: String, data: JSONObject)

        /** It is tried again until `disconnect`. */
        fun onLost()

        /** It wants another code. Nothing is tried again. */
        fun onRefused()
    }

    var isLive = false
        private set

    private val main = Handler(Looper.getMainLooper())
    private var socket: WebSocket? = null
    private var topics = emptyList<String>()
    private var failures = 0
    private val retry = Runnable { open() }
    private val silence = Runnable { lost() }

    /** Follow these topics, and connect if need be. */
    fun follow(wanted: List<String>) {
        if (wanted == topics) return
        val wasIdle = topics.isEmpty()
        topics = wanted
        when {
            wasIdle -> open()
            isLive -> socket?.send(
                JSONObject().put("type", "subscribe").put("topics", JSONArray(wanted)).toString(),
            )
            // Not open yet: with other topics, then.
            socket != null -> open()
        }
    }

    fun disconnect() {
        topics = emptyList()
        failures = 0
        close()
    }

    /** Try now and not when the wait is over, such as when the network is back. */
    fun retryNow() {
        if (topics.isEmpty() || socket != null) return
        failures = 0
        open()
    }

    /** `done` gets null if it didn't work. */
    fun get(path: String, done: (JSONObject?) -> Unit) = call(request(path), ::json, done)

    fun post(path: String, body: JSONObject? = null, done: (JSONObject?) -> Unit = {}) {
        val json = body?.toString().orEmpty().toRequestBody(JSON.takeIf { body != null })
        call(request(path).post(json), ::json, done)
    }

    /** `read` gets the bytes on another thread, and `done` what it makes of them. */
    fun <T> getBytes(path: String, read: (ByteArray) -> T?, done: (T?) -> Unit) =
        call(request(path), { read(it.body.bytes()) }, done)

    private fun request(path: String) = Request.Builder().url("$address/api/v1$path").apply {
        if (token != null) header("Authorization", "Bearer $token")
    }

    private fun json(answer: Response): JSONObject? = try {
        JSONObject(answer.body.string())
    } catch (_: JSONException) {
        // An answer without anything in it.
        JSONObject()
    }

    private fun <T> call(request: Request.Builder, read: (Response) -> T?, done: (T?) -> Unit) {
        client.newCall(request.build()).enqueue(
            object : Callback {
                override fun onFailure(call: Call, e: IOException) {
                    Log.w("AudioNinja", "${call.request().url.encodedPath}: $e")
                    tell(null)
                }

                override fun onResponse(call: Call, response: Response) = tell(
                    try {
                        response.use { if (it.isSuccessful) read(it) else null }
                    } catch (_: IOException) {
                        null
                    },
                )

                private fun tell(what: T?) {
                    main.post { done(what) }
                }
            },
        )
    }

    private fun open() {
        close()
        socket = client.newWebSocket(
            request("/events?topics=${topics.joinToString(",")}").build(),
            Events(),
        )
        main.postDelayed(silence, SILENCE_LIMIT_MS)
    }

    private fun close() {
        main.removeCallbacks(retry)
        main.removeCallbacks(silence)
        isLive = false
        // First, so that nothing it still says counts.
        val old = socket
        socket = null
        old?.cancel()
    }

    private fun lost() {
        close()
        // 1, 2, 4 … 30 s, each a bit off, so that phones don't all come back at once.
        val wait = minOf(FIRST_RETRY_MS shl minOf(failures, 5), MAX_RETRY_MS)
        failures += 1
        main.postDelayed(retry, (wait * (0.75 + Math.random() / 2)).toLong())
        listener.onLost()
    }

    private inner class Events : WebSocketListener() {
        /** OkHttp calls from a thread of its own, and still for a moment after `cancel`. */
        private fun whileCurrent(from: WebSocket, work: () -> Unit) {
            main.post { if (from === socket) work() }
        }

        override fun onMessage(webSocket: WebSocket, text: String) {
            val event = try {
                JSONObject(text)
            } catch (_: JSONException) {
                return
            }
            whileCurrent(webSocket) {
                main.removeCallbacks(silence)
                main.postDelayed(silence, SILENCE_LIMIT_MS)
                val topic = event.optString("type")
                if (topic == "hello") {
                    isLive = true
                    failures = 0
                    listener.onLive()
                } else {
                    event.optJSONObject("data")?.let { listener.onEvent(topic, it) }
                }
            }
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) =
            whileCurrent(webSocket) { lost() }

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            val refused = response?.code == UNAUTHORIZED
            whileCurrent(webSocket) {
                if (refused) {
                    disconnect()
                    listener.onRefused()
                } else {
                    lost()
                }
            }
        }
    }

    companion object {
        private val JSON = "application/json".toMediaType()

        val client: OkHttpClient by lazy {
            OkHttpClient.Builder().connectTimeout(8, TimeUnit.SECONDS).build()
        }
    }
}
