// SPDX-License-Identifier: Apache-2.0

package io.github.mr_u0b0dy.audioninja

import android.content.Context

/** The speaker itself: crates/android/src/speaker.rs, the same as `audio-ninja-speaker` runs. */
object SpeakerCore {
    private var hasWindow = false

    init {
        System.loadLibrary("audio_ninja_android")
    }

    /** Play as `wish` (JSON) says. What is wrong with it, or null. */
    fun play(context: Context, wish: String): String? {
        if (!hasWindow) attach(context.applicationContext)
        return start(wish)
    }

    /**
     * Tauri is about to tell what runs here which app this is, and fails if `play` has, for a
     * speaker that started without a window. Then it ends first. Whether it has to play again.
     */
    fun windowComes(): Boolean {
        if (hasWindow) return false
        hasWindow = true
        return detach()
    }

    private external fun attach(app: Context)

    private external fun detach(): Boolean

    private external fun start(wish: String): String?

    external fun stop()

    /** Silent, but still in time. */
    external fun mute(muted: Boolean)

    /** Android plays somewhere else now. `latencyMs` is -1 unless someone has set one. */
    external fun outputChanged(bluetooth: Boolean, latencyMs: Int)

    /** How full the phone is, for the daemon to show. `percent` is -1 if it has no battery. */
    external fun battery(percent: Int, charging: Boolean)

    /** How it goes, as JSON. */
    external fun status(): String
}
