package com.margelo.nitro.app.clipboard

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import com.facebook.proguard.annotations.DoNotStrip
import com.margelo.nitro.renderer.AndroidHost

@DoNotStrip
final class HybridClipboard : HybridClipboardSpec() {
  companion object : HybridClipboardSpec.Companion {
    override fun setString(value: String) {
      val context = AndroidHost.context
      val manager = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        ?: return
      manager.setPrimaryClip(ClipData.newPlainText("zhermex", value))
    }

    override fun getString(): String? {
      val context = AndroidHost.context
      val manager = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
        ?: return null
      val clip = manager.primaryClip ?: return null
      if (clip.itemCount <= 0) return null
      return clip.getItemAt(0)?.coerceToText(context)?.toString()
    }
  }
}
