package com.margelo.nitro.app.keychain

import com.facebook.proguard.annotations.DoNotStrip

@DoNotStrip
final class HybridKeychain : HybridKeychainSpec() {
  companion object : HybridKeychainSpec.Companion {
    private val memoryFallback = mutableMapOf<String, String>()

    override fun getString(service: String, account: String): String? {
      return memoryFallback["$service:$account"]
    }

    override fun setString(service: String, account: String, value: String) {
      memoryFallback["$service:$account"] = value
    }

    override fun remove(service: String, account: String): Boolean {
      return memoryFallback.remove("$service:$account") != null
    }
  }
}
