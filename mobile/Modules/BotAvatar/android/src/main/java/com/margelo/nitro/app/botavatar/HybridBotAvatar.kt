package com.margelo.nitro.app.botavatar

import android.view.View
import com.margelo.nitro.renderer.AndroidHost
import com.margelo.nitro.renderer.NativeView
import com.margelo.nitro.renderer.ViewOperations
import com.margelo.nitro.renderer.ViewState

/**
 * iOS renders the real avatar via the vendored SwiftUI BotAvatarsKit; Android
 * is a rejecting stub that mounts an empty view.
 */
final class HybridBotAvatar
private constructor(
  override val nativeState: ViewState,
) : HybridBotAvatarSpec(), NativeView, ViewOperations by nativeState {
  init {
    nativeState.bind(this)
  }

  override var botType: String = "clover"
  override var state: String = "default"
  override var color: String? = null
  override var shading: String = "fabric"
  override var face: String? = null
  override var theme: String = "auto"
  override var speed: Double = 1.0
  override var paused: Boolean = false
  override var size: Double = 20.0

  companion object : HybridBotAvatarSpec.Companion {
    override fun constructor(): HybridBotAvatar {
      val state = ViewState(View(AndroidHost.context))
      return HybridBotAvatar(state)
    }
  }
}
