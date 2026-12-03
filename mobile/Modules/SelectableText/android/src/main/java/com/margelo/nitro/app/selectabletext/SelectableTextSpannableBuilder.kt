package com.margelo.nitro.app.selectabletext

import android.graphics.Typeface
import android.net.Uri
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.TypefaceSpan
import android.text.style.URLSpan
import android.text.style.UnderlineSpan

internal object SelectableTextSpannableBuilder {
  private val allowedSchemes = setOf("http", "https", "mailto")

  fun rgbaToArgb(rgbaDouble: Double): Int {
    val rgba = rgbaDouble.toLong()
    val r = ((rgba shr 24) and 0xff).toInt()
    val g = ((rgba shr 16) and 0xff).toInt()
    val b = ((rgba shr 8) and 0xff).toInt()
    val a = (rgba and 0xff).toInt()
    return (a shl 24) or (r shl 16) or (g shl 8) or b
  }

  fun build(
    runs: Array<SelectableTextRun>,
    monospace: Boolean,
    linkColorArgb: Int?,
  ): Pair<SpannableStringBuilder, Boolean> {
    val builder = SpannableStringBuilder()
    var hasLinks = false

    for (run in runs) {
      if (run.text.isEmpty()) continue
      val start = builder.length
      builder.append(run.text)
      val end = builder.length
      val flags = Spanned.SPAN_EXCLUSIVE_EXCLUSIVE

      val isBold = run.bold == true
      val isItalic = run.italic == true
      val style = when {
        isBold && isItalic -> Typeface.BOLD_ITALIC
        isBold -> Typeface.BOLD
        isItalic -> Typeface.ITALIC
        else -> null
      }
      if (style != null) {
        builder.setSpan(StyleSpan(style), start, end, flags)
      }

      if (run.code == true || monospace) {
        builder.setSpan(TypefaceSpan("monospace"), start, end, flags)
        if (run.code == true && !monospace) {
          builder.setSpan(RelativeSizeSpan(0.92f), start, end, flags)
        }
      }

      if (run.strikethrough == true) {
        builder.setSpan(StrikethroughSpan(), start, end, flags)
      }

      val safeHref = sanitizeHref(run.href)
      if (run.underline == true || safeHref != null) {
        builder.setSpan(UnderlineSpan(), start, end, flags)
      }

      val runColor = run.color
      if (runColor != null) {
        builder.setSpan(ForegroundColorSpan(rgbaToArgb(runColor)), start, end, flags)
      } else if (safeHref != null && linkColorArgb != null) {
        builder.setSpan(ForegroundColorSpan(linkColorArgb), start, end, flags)
      }

      val runBg = run.backgroundColor
      if (runBg != null) {
        builder.setSpan(BackgroundColorSpan(rgbaToArgb(runBg)), start, end, flags)
      }

      if (safeHref != null) {
        hasLinks = true
        builder.setSpan(URLSpan(safeHref), start, end, flags)
      }
    }

    return builder to hasLinks
  }

  private fun sanitizeHref(href: String?): String? {
    if (href.isNullOrEmpty()) return null
    val uri = runCatching { Uri.parse(href) }.getOrNull() ?: return null
    val scheme = uri.scheme?.lowercase() ?: return null
    return if (scheme in allowedSchemes) href else null
  }
}
