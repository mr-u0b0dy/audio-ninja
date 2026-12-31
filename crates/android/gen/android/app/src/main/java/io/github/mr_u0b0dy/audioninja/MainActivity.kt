// SPDX-License-Identifier: Apache-2.0

package io.github.mr_u0b0dy.audioninja

import android.os.Build
import android.os.Bundle
import android.view.View
import android.webkit.WebView
import androidx.activity.addCallback
import androidx.activity.enableEdgeToEdge
import androidx.appcompat.app.AlertDialog
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

/** The first version of Chromium's WebView with everything the app's styles use (`color-mix`). */
private const val OLDEST_WEBVIEW = 111

/** The window: the app (crates/gui/ui) between the system's bars. */
class MainActivity : TauriActivity() {
    private val bridge = Bridge(this)

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        // Android would put a white or black strip behind its buttons.
        window.isNavigationBarContrastEnforced = false
        // Before Android 12, "back" on the first view would end the app, and the controls with it.
        // Tauri goes first, with the page's own way back.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            onBackPressedDispatcher.addCallback(this) { moveTaskToBack(true) }
        }
        super.onCreate(savedInstanceState)

        // The app ends where the bars, a camera hole or the keyboard begin.
        ViewCompat.setOnApplyWindowInsetsListener(findViewById(android.R.id.content)) { content: View, insets ->
            val taken = insets.getInsets(
                WindowInsetsCompat.Type.systemBars() or
                    WindowInsetsCompat.Type.displayCutout() or
                    WindowInsetsCompat.Type.ime(),
            )
            content.setPadding(taken.left, taken.top, taken.right, taken.bottom)
            WindowInsetsCompat.CONSUMED
        }

        // Too old, the app would stay an empty page.
        val webView = version.substringBefore('.').toIntOrNull()
        if (webView != null && webView < OLDEST_WEBVIEW) {
            AlertDialog.Builder(this)
                .setMessage(R.string.old_webview)
                .setPositiveButton(android.R.string.ok, null)
                .show()
        }
    }

    override fun onStart() {
        super.onStart()
        Remote.of(this).inFront(this)
    }

    override fun onStop() {
        Remote.of(this).left(this)
        super.onStop()
    }

    /** Before the page loads, so that it finds the bridge from its first line on. */
    override fun onWebViewCreate(webView: WebView) {
        webView.addJavascriptInterface(bridge, "AudioNinjaAndroid")
        // White until the page has drawn, otherwise.
        webView.setBackgroundColor(getColor(R.color.ground))
    }
}
