package com.margelo.nitro.app.horizontalscroll

import android.content.Context
import android.graphics.Canvas
import android.view.MotionEvent
import android.widget.HorizontalScrollView
import com.margelo.nitro.renderer.GestureHost
import com.margelo.nitro.renderer.ViewState

internal class NitroHorizontalScrollView(context: Context) :
  HorizontalScrollView(context), GestureHost {
  override var observeTouch: ((MotionEvent) -> Unit)? = null

  override fun dispatchTouchEvent(event: MotionEvent): Boolean {
    if (!isEnabled) return false
    observeTouch?.invoke(event)
    val handled = super.dispatchTouchEvent(event)
    return handled || observeTouch != null
  }

  override fun dispatchDraw(canvas: Canvas) {
    if ((tag as? ViewState)?.clipsContent != true) {
      super.dispatchDraw(canvas)
      return
    }
    val save = canvas.save()
    canvas.clipRect(scrollX, scrollY, scrollX + width, scrollY + height)
    super.dispatchDraw(canvas)
    canvas.restoreToCount(save)
  }
}
