package com.margelo.nitro.app.selectabletext

import android.content.Intent
import android.net.Uri
import android.text.Spannable
import android.text.method.ArrowKeyMovementMethod
import android.text.style.ClickableSpan
import android.text.style.URLSpan
import android.view.MotionEvent
import android.widget.TextView

/**
 * Movement method that preserves native text selection (from ArrowKeyMovementMethod)
 * while opening tapped links cleanly in the system browser.
 */
internal object SelectableLinkMovementMethod : ArrowKeyMovementMethod() {
  private val allowedSchemes = setOf("http", "https", "mailto")

  override fun onTouchEvent(widget: TextView, buffer: Spannable, event: MotionEvent): Boolean {
    if (event.action == MotionEvent.ACTION_UP) {
      val x = (event.x - widget.totalPaddingLeft + widget.scrollX).toInt()
      val y = (event.y - widget.totalPaddingTop + widget.scrollY).toInt()
      val layout = widget.layout
      if (layout != null) {
        val line = layout.getLineForVertical(y)
        val offset = layout.getOffsetForHorizontal(line, x.toFloat())
        val links = buffer.getSpans(offset, offset, ClickableSpan::class.java)
        if (links.isNotEmpty()) {
          val span = links[0]
          if (span is URLSpan) {
            openUrl(widget, span.url)
          } else {
            span.onClick(widget)
          }
          return true
        }
      }
    }
    return super.onTouchEvent(widget, buffer, event)
  }

  private fun openUrl(widget: TextView, rawUrl: String) {
    val uri = runCatching { Uri.parse(rawUrl) }.getOrNull() ?: return
    val scheme = uri.scheme?.lowercase() ?: return
    if (scheme !in allowedSchemes) return
    val intent = Intent(Intent.ACTION_VIEW, uri).apply {
      addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    }
    runCatching {
      widget.context.startActivity(intent)
    }
  }
}
