package com.margelo.nitro.app.attachmentpicker

import com.margelo.nitro.core.Callback
import com.margelo.nitro.core.Promise
import java.io.File

class HybridAttachmentPicker : HybridAttachmentPickerSpec() {
  @Volatile
  private var onPasteCallback: Callback<(items: Array<PickedAttachment>) -> Unit>? = null

  override fun pickImages(maxSelection: Double): Promise<Array<PickedAttachment>> =
    Promise.resolved(emptyArray())

  override fun pickFiles(maxSelection: Double): Promise<Array<PickedAttachment>> =
    Promise.resolved(emptyArray())

  override fun hasClipboardAttachment(): Boolean = false

  override fun readClipboardAttachments(): Promise<Array<PickedAttachment>> =
    Promise.resolved(emptyArray())

  override fun setOnPasteAttachments(callback: Callback<(items: Array<PickedAttachment>) -> Unit>?) {
    onPasteCallback = callback
  }

  override fun removeTempFile(path: String) {
    if (path.isBlank()) return
    try {
      val file = File(path)
      if (file.exists() && file.path.contains("zhermex-picked")) {
        file.delete()
      }
    } catch (_: Throwable) {
      // Best-effort cleanup.
    }
  }

  companion object : HybridAttachmentPickerSpec.Companion {
    override fun constructor() = HybridAttachmentPicker()
  }
}
