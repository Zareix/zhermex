package com.margelo.nitro.app.selectabletext

import android.graphics.Typeface
import android.os.Build
import android.text.Layout
import android.text.method.ArrowKeyMovementMethod
import android.util.TypedValue
import android.view.Gravity
import android.view.View as AndroidView
import android.widget.TextView
import com.margelo.nitro.renderer.AndroidHost
import com.margelo.nitro.renderer.NativeView
import com.margelo.nitro.renderer.ViewOperations
import com.margelo.nitro.renderer.ViewState
import kotlin.math.ceil

final class HybridNativeSelectableText
private constructor(
  private val textView: TextView,
  override val nativeState: ViewState,
) : HybridNativeSelectableTextSpec(), NativeView, ViewOperations by nativeState {
  private var needsTextUpdate = true

  override var text: String? = null
    set(value) {
      if (field == value) return
      field = value
      needsTextUpdate = true
    }

  override var runs: Array<SelectableTextRun>? = null
    set(value) {
      if (field.contentEquals(value)) return
      field = value
      needsTextUpdate = true
    }

  override var color: Double = 0x000000ff.toDouble()
    set(value) {
      if (field == value) return
      field = value
      needsTextUpdate = true
    }

  override var fontSize: Double = 15.0
    set(value) {
      if (field == value) return
      field = value
      needsTextUpdate = true
    }

  override var fontWeight: SelectableFontWeight = SelectableFontWeight.REGULAR
    set(value) {
      if (field == value) return
      field = value
      needsTextUpdate = true
    }

  override var lineHeight: Double? = null
    set(value) {
      if (field == value) return
      field = value
      needsTextUpdate = true
    }

  override var textAlign: SelectableTextAlignment? = null
    set(value) {
      if (field == value) return
      field = value
      needsTextUpdate = true
    }

  override var monospace: Boolean = false
    set(value) {
      if (field == value) return
      field = value
      needsTextUpdate = true
    }

  override var linkColor: Double? = null
    set(value) {
      if (field == value) return
      field = value
      needsTextUpdate = true
    }

  override var noWrap: Boolean = false
    set(value) {
      if (field == value) return
      field = value
      needsTextUpdate = true
    }

  override fun afterUpdate() {
    nativeState.afterUpdate()
    if (!needsTextUpdate) return
    needsTextUpdate = false

    textView.setTextColor(SelectableTextSpannableBuilder.rgbaToArgb(color))
    textView.setTextSize(TypedValue.COMPLEX_UNIT_SP, fontSize.toFloat())
    updateTypeface()
    updateLineHeight()
    updateAlignment()
    textView.setHorizontallyScrolling(noWrap)

    val resolvedLinkColor = linkColor?.let(SelectableTextSpannableBuilder::rgbaToArgb)
    if (resolvedLinkColor != null) {
      textView.setLinkTextColor(resolvedLinkColor)
    }

    val currentRuns = runs
    if (currentRuns != null) {
      val (spanned, hasLinks) = SelectableTextSpannableBuilder.build(
        runs = currentRuns,
        monospace = monospace,
        linkColorArgb = resolvedLinkColor,
      )
      textView.text = spanned
      textView.movementMethod =
        if (hasLinks) SelectableLinkMovementMethod else ArrowKeyMovementMethod.getInstance()
    } else {
      textView.text = text ?: ""
      textView.movementMethod = ArrowKeyMovementMethod.getInstance()
    }

    nativeState.layoutNode.markDirty()
  }

  private fun updateTypeface() {
    val base = if (monospace) Typeface.MONOSPACE else Typeface.DEFAULT
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
      val weight = when (fontWeight) {
        SelectableFontWeight.REGULAR -> 400
        SelectableFontWeight.MEDIUM -> 500
        SelectableFontWeight.SEMIBOLD -> 600
        SelectableFontWeight.BOLD -> 700
      }
      textView.typeface = Typeface.create(base, weight, false)
    } else {
      val style = when (fontWeight) {
        SelectableFontWeight.BOLD, SelectableFontWeight.SEMIBOLD -> Typeface.BOLD
        else -> Typeface.NORMAL
      }
      textView.setTypeface(base, style)
    }
  }

  private fun updateLineHeight() {
    val height = lineHeight ?: return
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
      val metrics = textView.resources.displayMetrics
      val pixels = ceil(
        TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_SP, height.toFloat(), metrics)
      ).toInt()
      if (pixels > 0) {
        textView.lineHeight = pixels
      }
    }
  }

  private fun updateAlignment() {
    val align = textAlign
    if (align == null) {
      textView.textAlignment = AndroidView.TEXT_ALIGNMENT_VIEW_START
      return
    }
    textView.textAlignment = AndroidView.TEXT_ALIGNMENT_GRAVITY
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
      textView.justificationMode =
        if (align == SelectableTextAlignment.JUSTIFY) {
          Layout.JUSTIFICATION_MODE_INTER_WORD
        } else {
          Layout.JUSTIFICATION_MODE_NONE
        }
    }
    textView.gravity = when (align) {
      SelectableTextAlignment.START, SelectableTextAlignment.JUSTIFY -> Gravity.START
      SelectableTextAlignment.CENTER -> Gravity.CENTER_HORIZONTAL
      SelectableTextAlignment.END -> Gravity.END
    }
  }

  init {
    textView.setTextIsSelectable(true)
    textView.includeFontPadding = false
    nativeState.bind(this)
  }

  companion object : HybridNativeSelectableTextSpec.Companion {
    override fun constructor(): HybridNativeSelectableText {
      val view = TextView(AndroidHost.context)
      return HybridNativeSelectableText(view, ViewState(view))
    }
  }
}
