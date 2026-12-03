package com.margelo.nitro.app.horizontalscroll

import com.margelo.nitro.renderer.AndroidHost
import com.margelo.nitro.renderer.NativeView
import com.margelo.nitro.renderer.ViewOperations
import com.margelo.nitro.renderer.ViewState

final class HybridHorizontalScroll
private constructor(
  private val scrollView: NitroHorizontalScrollView,
  override val nativeState: ViewState,
) : HybridHorizontalScrollSpec(), NativeView, ViewOperations by nativeState {
  init {
    nativeState.bind(this)
  }

  override var showsHorizontalScrollIndicator: Boolean
    get() = scrollView.isHorizontalScrollBarEnabled
    set(value) {
      scrollView.isHorizontalScrollBarEnabled = value
    }

  override var contentWidth: Double? = null
    set(value) {
      if (field == value) return
      field = value
      scrollView.requestLayout()
    }

  companion object : HybridHorizontalScrollSpec.Companion {
    override fun constructor(): HybridHorizontalScroll {
      val view = NitroHorizontalScrollView(AndroidHost.context)
      view.isVerticalScrollBarEnabled = false
      view.isHorizontalScrollBarEnabled = true
      view.isNestedScrollingEnabled = true
      view.clipChildren = false
      view.clipToPadding = false
      val state = ViewState(view)
      return HybridHorizontalScroll(view, state)
    }
  }
}
