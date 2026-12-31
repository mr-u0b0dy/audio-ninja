// SPDX-License-Identifier: Apache-2.0

package io.github.mr_u0b0dy.audioninja

import android.content.ActivityNotFoundException
import android.content.Intent
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.net.Uri
import android.webkit.JavascriptInterface
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.view.WindowCompat
import java.io.IOException

private const val RELEASES = "https://github.com/mr-u0b0dy/audio-ninja/releases"
private const val LICENCES = "THIRD-PARTY-LICENSES.txt"

/**
 * What the app asks of Android: `window.AudioNinjaAndroid`, typed in crates/gui/ui/src/phone.ts.
 * The page calls these on a thread of their own.
 */
class Bridge(private val activity: MainActivity) {
    /** The text on its way into the file that someone is choosing a place for. */
    private var unsaved: String? = null

    private val choosePlace =
        activity.registerForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
            val text = unsaved
            unsaved = null
            result.data?.data?.let { place -> if (text != null) write(place, text) }
        }

    /** Colours around the app: `ground` is the page's, as `#rrggbb`. */
    @JavascriptInterface
    fun paint(ground: String, dark: Boolean) = activity.runOnUiThread {
        val window = activity.window
        window.setBackgroundDrawable(ColorDrawable(Color.parseColor(ground)))
        WindowCompat.getInsetsController(window, window.decorView).run {
            isAppearanceLightStatusBars = !dark
            isAppearanceLightNavigationBars = !dark
        }
    }

    /** Android's own dialog asks where. A WebView has no downloads. */
    @JavascriptInterface
    fun save(name: String, type: String, text: String) = activity.runOnUiThread {
        unsaved = text
        val ask = Intent(Intent.ACTION_CREATE_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType(type)
            .putExtra(Intent.EXTRA_TITLE, name)
        try {
            choosePlace.launch(ask)
        } catch (_: ActivityNotFoundException) {
            say(R.string.not_saved)
        }
    }

    /**
     * Whether a browser opened the page. The address may come from a daemon on another
     * computer, so nothing but a page of our releases is opened.
     */
    @JavascriptInterface
    fun openReleasePage(url: String): Boolean {
        val page = url.removePrefix(RELEASES)
        if (page == url || !Regex("(/[A-Za-z0-9/.+-]*)?").matches(page) || ".." in page) return false
        return try {
            activity.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(url)))
            true
        } catch (_: ActivityNotFoundException) {
            false
        }
    }

    /** The licences of everything third-party in the app; empty in a build made without them. */
    @JavascriptInterface
    fun licences(): String = try {
        activity.assets.open(LICENCES).bufferedReader().use { it.readText() }
    } catch (_: IOException) {
        ""
    }

    private fun write(place: Uri, text: String) {
        try {
            val file = activity.contentResolver.openOutputStream(place, "wt") ?: throw IOException()
            file.bufferedWriter().use { it.write(text) }
        } catch (_: IOException) {
            say(R.string.not_saved)
        }
    }

    private fun say(what: Int) = Toast.makeText(activity, what, Toast.LENGTH_LONG).show()
}
