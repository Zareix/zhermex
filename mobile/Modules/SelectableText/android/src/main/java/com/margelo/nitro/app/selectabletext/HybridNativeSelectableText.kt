package com.margelo.nitro.app.selectabletext

import android.graphics.Typeface
import android.util.TypedValue
import android.widget.TextView
import com.margelo.nitro.renderer.AndroidHost
import com.margelo.nitro.renderer.NativeView
import com.margelo.nitro.renderer.ViewOperations
import com.margelo.nitro.renderer.ViewState

class HybridNativeSelectableText
private constructor(
  private val textView: TextView,
  override val nativeState: ViewState,
) : HybridNativeSelectableTextSpec(), NativeView, ViewOperations by nativeState {
  override var text: String? = null
    set(value) {
      field = value
      textView.text = value ?: ""
    }

  override var color: Double = 0x000000ff.toDouble()
    set(value) {
      field = value
      val rgba = value.toLong()
      val r = ((rgba shr 24) and 0xff).toInt()
      val g = ((rgba shr 16) and 0xff).toInt()
      val b = ((rgba shr 8) and 0xff).toInt()
      val a = (rgba and 0xff).toInt()
      textView.setTextColor((a shl 24) or (r shl 16) or (g shl 8) or b)
    }

  override var fontSize: Double = 15.0
    set(value) {
      field = value
      textView.setTextSize(TypedValue.COMPLEX_UNIT_SP, value.toFloat())
    }

  override var fontWeight: SelectableFontWeight = SelectableFontWeight.REGULAR
    set(value) {
      field = value
      updateTypeface()
    }

  override var lineHeight: Double? = null

  override var textAlign: SelectableTextAlignment? = null

  override var monospace: Boolean = false
    set(value) {
      field = value
      updateTypeface()
    }

  private fun updateTypeface() {
    val base = if (monospace) Typeface.MONOSPACE else Typeface.DEFAULT
    val style = when (fontWeight) {
      SelectableFontWeight.BOLD, SelectableFontWeight.SEMIBOLD -> Typeface.BOLD
      else -> Typeface.NORMAL
    }
    textView.setTypeface(base, style)
  }

  init {
    textView.setTextIsSelectable(true)
    nativeState.bind(this)
  }

  companion object : HybridNativeSelectableTextSpec.Companion {
    override fun constructor(): HybridNativeSelectableText {
      val view = TextView(AndroidHost.context)
      return HybridNativeSelectableText(view, ViewState(view))
    }
  }
}
