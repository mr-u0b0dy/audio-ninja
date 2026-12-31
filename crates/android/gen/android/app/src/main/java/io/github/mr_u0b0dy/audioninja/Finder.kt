// SPDX-License-Identifier: Apache-2.0

package io.github.mr_u0b0dy.audioninja

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.Handler
import android.os.Looper
import java.net.Inet4Address
import java.net.InetAddress
import org.json.JSONArray
import org.json.JSONObject

/** What the daemon announces (crates/daemon/src/pairing.rs). */
private const val SERVICE = "_audio-ninja._tcp"

/** Stop looking this long after the page last asked: it costs battery. */
private const val REST_MS = 5_000L

/** The daemons that announce themselves on this network, by the names of their computers. */
class Finder(context: Context) {
    private val nsd = context.getSystemService(NsdManager::class.java)

    // Everything below is used on the main thread, but for `answer`.
    private val main = Handler(Looper.getMainLooper())
    private val addresses = sortedMapOf<String, String>()
    private val waiting = ArrayDeque<NsdServiceInfo>()
    private var resolving = false
    private var search: Search? = null
    private val rest = Runnable { stop() }

    @Volatile
    private var answer = "[]"

    /** Those found so far, as JSON. Starts looking, and goes on while this is called. */
    fun found(): String {
        main.post {
            main.removeCallbacks(rest)
            main.postDelayed(rest, REST_MS)
            if (search == null) start()
        }
        return answer
    }

    private fun start() {
        val started = Search()
        search = started
        try {
            nsd.discoverServices(SERVICE, NsdManager.PROTOCOL_DNS_SD, started)
        } catch (_: RuntimeException) {
            // No permission any more, or too many searches: the next call tries again.
            search = null
        }
    }

    private fun stop() {
        search?.let {
            try {
                nsd.stopServiceDiscovery(it)
            } catch (_: IllegalArgumentException) {
                // It never got to start.
            }
        }
        search = null
        waiting.clear()
        addresses.clear()
        tell()
    }

    private fun tell() {
        val list = JSONArray()
        for ((name, address) in addresses) {
            list.put(JSONObject().put("name", name).put("address", address))
        }
        answer = list.toString()
    }

    /** Android before 14 can ask for the address of only one at a time. */
    @Suppress("DEPRECATION")
    private fun resolveNext() {
        if (resolving) return
        val service = waiting.removeFirstOrNull() ?: return
        val from = search
        resolving = true
        nsd.resolveService(
            service,
            object : NsdManager.ResolveListener {
                override fun onServiceResolved(info: NsdServiceInfo) = done(address(info))

                override fun onResolveFailed(info: NsdServiceInfo, error: Int) = done(null)

                private fun done(address: String?) {
                    main.post {
                        resolving = false
                        if (address != null && from != null && from === search) {
                            addresses[service.serviceName] = address
                            tell()
                        }
                        resolveNext()
                    }
                }
            },
        )
    }

    /** IPv4 first: a link-local IPv6 address works in no URL. */
    @Suppress("DEPRECATION")
    private fun address(info: NsdServiceInfo): String? {
        val all: List<InetAddress> =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
                info.hostAddresses
            } else {
                listOfNotNull(info.host)
            }
        val best = all.firstOrNull { it is Inet4Address } ?: all.firstOrNull { !it.isLinkLocalAddress }
        val host = best?.hostAddress ?: return null
        return if (best is Inet4Address) "http://$host:${info.port}" else "http://[$host]:${info.port}"
    }

    private inner class Search : NsdManager.DiscoveryListener {
        /** Android calls from a thread of its own, and still for a moment after a stop. */
        private fun whileCurrent(work: () -> Unit) {
            main.post { if (search === this) work() }
        }

        override fun onServiceFound(service: NsdServiceInfo) = whileCurrent {
            waiting.add(service)
            resolveNext()
        }

        override fun onServiceLost(service: NsdServiceInfo) = whileCurrent {
            addresses.remove(service.serviceName)
            tell()
        }

        override fun onStartDiscoveryFailed(type: String, error: Int) = whileCurrent { search = null }

        override fun onStopDiscoveryFailed(type: String, error: Int) = Unit

        override fun onDiscoveryStarted(type: String) = Unit

        override fun onDiscoveryStopped(type: String) = Unit
    }
}
