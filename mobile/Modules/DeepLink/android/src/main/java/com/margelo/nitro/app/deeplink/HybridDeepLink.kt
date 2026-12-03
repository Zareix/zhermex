package com.margelo.nitro.app.deeplink

import com.facebook.proguard.annotations.DoNotStrip
import com.margelo.nitro.core.Callback
import com.margelo.nitro.core.callAndForget

@DoNotStrip
final class HybridDeepLink : HybridDeepLinkSpec() {
  companion object : HybridDeepLinkSpec.Companion {
    private var pendingUrl: String? = null
    private val listeners = mutableSetOf<Callback<(url: String) -> Unit>>()

    @JvmStatic
    fun dispatchUrl(url: String) {
      val trimmed = url.trim()
      if (trimmed.isEmpty()) return
      if (listeners.isEmpty()) {
        pendingUrl = trimmed
        return
      }
      pendingUrl = null
      val snapshot = listeners.toList()
      for (listener in snapshot) {
        listener.callAndForget(trimmed)
      }
    }

    override fun consumePendingUrl(): String? {
      val url = pendingUrl
      pendingUrl = null
      return url
    }

    override fun addOnUrlListener(listener: Callback<(url: String) -> Unit>): DeepLinkSubscription {
      listeners.add(listener)
      val remove: Callback<() -> Unit> =
        Callback.native {
          listeners.remove(listener)
          Unit
        }
      return DeepLinkSubscription(remove)
    }
  }
}
