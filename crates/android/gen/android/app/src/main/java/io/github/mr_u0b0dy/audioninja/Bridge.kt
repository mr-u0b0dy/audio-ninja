// SPDX-License-Identifier: Apache-2.0

package io.github.mr_u0b0dy.audioninja

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.Color
import android.graphics.drawable.ColorDrawable
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.Build
import android.provider.Settings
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

    private val askForNetwork =
        activity.registerForActivityResult(ActivityResultContracts.RequestPermission()) {}

    /** What to play here, until someone has said whether the notification may show. */
    private var wish: String? = null

    // Either way: without the notification, the app itself has a button to stop.
    private val askForNotices =
        activity.registerForActivityResult(ActivityResultContracts.RequestPermission()) { playHereNow() }

    private val askForMicrophone =
        activity.registerForActivityResult(ActivityResultContracts.RequestPermission()) { isAllowed ->
            if (isAllowed) microphone.listen() else microphone.refused()
        }

    private val microphone by lazy { PhoneMicrophone(activity) }

    // Android has no services for the activity before it is created.
    private val vault by lazy { Vault(activity) }
    private val finder by lazy { Finder(activity) }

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

    /** Keep a text for the next start, encrypted; false if that isn't possible. */
    @JavascriptInterface
    fun keep(name: String, text: String): Boolean {
        val isKept = vault.put(name, text)
        if (name == DAEMON_IN_USE) activity.runOnUiThread { Remote.of(activity).daemonChanged() }
        return isKept
    }

    /** What `keep` got; empty if nothing. */
    @JavascriptInterface
    fun recall(name: String): String = vault.get(name) ?: ""

    /** `ok`, `offline` (no Wi-Fi) or `blocked` (Android 17 and newer, until someone allows it). */
    @JavascriptInterface
    fun network(): String = when {
        !mayUseNetwork() -> "blocked"
        !isOnWifi() -> "offline"
        else -> "ok"
    }

    /** Android asks only if the answer isn't known yet. */
    @JavascriptInterface
    fun allowNetwork() = activity.runOnUiThread {
        if (!mayUseNetwork()) askForNetwork.launch(Manifest.permission.ACCESS_LOCAL_NETWORK)
    }

    /** This app's page in Android's settings, which has what it may do. */
    @JavascriptInterface
    fun openSettings() = activity.runOnUiThread {
        val page = Uri.fromParts("package", activity.packageName, null)
        activity.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, page))
    }

    /** The daemons on this network, as JSON: Finder.kt. */
    @JavascriptInterface
    fun found(): String = finder.found()

    /**
     * The phone becomes a speaker of the room: PhoneSpeaker.kt. `wish` is JSON from phone.ts. How it
     * goes is in `speaker`.
     */
    @JavascriptInterface
    fun playHere(wish: String) = activity.runOnUiThread {
        this.wish = wish
        if (mayNotify()) playHereNow() else askForNotices.launch(Manifest.permission.POST_NOTIFICATIONS)
    }

    /** The same for good: Permanent.kt. */
    @JavascriptInterface
    fun stay(wish: String) {
        Permanent.enter(activity, wish)
        playHere(wish)
        activity.runOnUiThread { activity.showForGood() }
    }

    @JavascriptInterface
    fun leave() = activity.runOnUiThread {
        Permanent.leave(activity)
        activity.showForGood()
    }

    /** Whether it is one for good, and what Android allows for that, as JSON. */
    @JavascriptInterface
    fun staying(): String = Permanent.status(activity)

    @JavascriptInterface
    fun allowInTheDark() = activity.runOnUiThread { Permanent.allowInTheDark(activity) }

    @JavascriptInterface
    fun allowOpening() = activity.runOnUiThread { Permanent.allowOpening(activity) }

    @JavascriptInterface
    fun stopHere() = activity.runOnUiThread { PhoneSpeaker.stop() }

    /** What the phone plays itself, as JSON. */
    @JavascriptInterface
    fun speaker(): String = PhoneSpeaker.status()

    /** Be the microphone of the next calibration: PhoneMicrophone.kt. How it goes is in `microphone`. */
    @JavascriptInterface
    fun listen() = activity.runOnUiThread {
        val permission = Manifest.permission.RECORD_AUDIO
        if (activity.checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED) {
            microphone.listen()
        } else {
            microphone.asking()
            askForMicrophone.launch(permission)
        }
    }

    @JavascriptInterface
    fun stopListening() = activity.runOnUiThread { microphone.stop() }

    /** How the phone does as a microphone, as JSON. */
    @JavascriptInterface
    fun microphone(): String = microphone.status()

    /** The app isn't in front any more. */
    fun left() = microphone.left()

    private fun playHereNow() {
        wish?.let { PhoneSpeaker.start(activity, it) }
        wish = null
    }

    private fun mayNotify() =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED

    private fun mayUseNetwork() =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.CINNAMON_BUN ||
            activity.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) ==
            PackageManager.PERMISSION_GRANTED

    /** A cable counts too, which some tablets and television boxes have, and so does a VPN to the home. */
    private fun isOnWifi(): Boolean {
        val networks = activity.getSystemService(ConnectivityManager::class.java)
        val now = networks.getNetworkCapabilities(networks.activeNetwork) ?: return false
        return listOf(
            NetworkCapabilities.TRANSPORT_WIFI,
            NetworkCapabilities.TRANSPORT_ETHERNET,
            NetworkCapabilities.TRANSPORT_VPN,
        ).any(now::hasTransport)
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
