package com.margelo.nitro.app.thinkingorb

import android.view.View
import com.margelo.nitro.renderer.AndroidHost
import com.margelo.nitro.renderer.NativeView
import com.margelo.nitro.renderer.ViewOperations
import com.margelo.nitro.renderer.ViewState

/**
 * iOS renders the real orb via the vendored SwiftUI ThinkingOrbsKit; Android
 * is a rejecting stub that mounts an empty view.
 */
final class HybridThinkingOrb
private constructor(
  override val nativeState: ViewState,
) : HybridThinkingOrbSpec(), NativeView, ViewOperations by nativeState {
  init {
    nativeState.bind(this)
  }

  override var state: String = "working"
  override var theme: String = "auto"
  override var speed: Double = 1.0
  override var paused: Boolean = false
  override var size: Double = 20.0

  companion object : HybridThinkingOrbSpec.Companion {
    override fun constructor(): HybridThinkingOrb {
      val state = ViewState(View(AndroidHost.context))
      return HybridThinkingOrb(state)
    }
  }
}
