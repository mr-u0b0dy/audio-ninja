// SPDX-License-Identifier: Apache-2.0

package io.github.mr_u0b0dy.audioninja

/** The speaker itself: crates/android/src/speaker.rs, the same as `audio-ninja-speaker` runs. */
object SpeakerCore {
    init {
        System.loadLibrary("audio_ninja_android")
    }

    /** Play as `wish` (JSON) says. What is wrong with it, or null. */
    external fun start(wish: String): String?

    external fun stop()

    /** Silent, but still in time. */
    external fun mute(muted: Boolean)

    /** Android plays somewhere else now. `latencyMs` is -1 unless someone has set one. */
    external fun outputChanged(bluetooth: Boolean, latencyMs: Int)

    /** How it goes, as JSON. */
    external fun status(): String
}
