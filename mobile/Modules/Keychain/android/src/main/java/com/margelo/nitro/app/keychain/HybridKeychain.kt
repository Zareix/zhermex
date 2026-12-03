package com.margelo.nitro.app.keychain

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import com.facebook.proguard.annotations.DoNotStrip
import com.margelo.nitro.renderer.AndroidHost
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

@DoNotStrip
final class HybridKeychain : HybridKeychainSpec() {
  companion object : HybridKeychainSpec.Companion {
    private const val PREFS_NAME = "zhermex.keychain"
    private const val KEY_ALIAS = "zhermex.keychain.v1"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val IV_SIZE = 12
    private const val TAG_BITS = 128

    // Values live AES/GCM-encrypted in SharedPreferences with the key in the
    // Android Keystore. Plaintext is cached per process because every API and
    // SSE request reads the token.
    private val cache = mutableMapOf<String, String>()

    private fun prefs() =
      AndroidHost.context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    private fun secretKey(): SecretKey {
      val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
      (store.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
      val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
      generator.init(
        KeyGenParameterSpec.Builder(
          KEY_ALIAS,
          KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
          .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
          .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
          .build()
      )
      return generator.generateKey()
    }

    private fun entryKey(service: String, account: String) = "$service:$account"

    override fun getString(service: String, account: String): String? {
      val key = entryKey(service, account)
      cache[key]?.let { return it }
      val stored = prefs().getString(key, null) ?: return null
      return try {
        val payload = Base64.decode(stored, Base64.NO_WRAP)
        if (payload.size <= IV_SIZE) return null
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(
          Cipher.DECRYPT_MODE,
          secretKey(),
          GCMParameterSpec(TAG_BITS, payload, 0, IV_SIZE),
        )
        val plain = cipher.doFinal(payload, IV_SIZE, payload.size - IV_SIZE)
        String(plain, Charsets.UTF_8).also { cache[key] = it }
      } catch (_: Exception) {
        // A lost key or corrupt entry must read as "no token", not crash requests.
        null
      }
    }

    override fun setString(service: String, account: String, value: String) {
      val key = entryKey(service, account)
      val cipher = Cipher.getInstance(TRANSFORMATION)
      cipher.init(Cipher.ENCRYPT_MODE, secretKey())
      val payload = cipher.iv + cipher.doFinal(value.toByteArray(Charsets.UTF_8))
      prefs().edit().putString(key, Base64.encodeToString(payload, Base64.NO_WRAP)).apply()
      cache[key] = value
    }

    override fun remove(service: String, account: String): Boolean {
      val key = entryKey(service, account)
      cache.remove(key)
      val existed = prefs().contains(key)
      prefs().edit().remove(key).apply()
      return existed
    }
  }
}
