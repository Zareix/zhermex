export const MAX_HTML_PREVIEW_BYTES = 2 * 1024 * 1024

export const STRICT_HTML_PREVIEW_CSP =
  "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; connect-src 'none'; form-action 'none'; frame-src 'none'; object-src 'none'; base-uri 'none'"

export const HTML_RESIZE_MESSAGE_TYPE = "zhermex:html-resize"

export function isHtmlAttachment(mimeType: string, filename: string): boolean {
  const mime = mimeType.toLowerCase().split(";")[0].trim()
  if (mime === "text/html" || mime === "application/xhtml+xml") {
    return true
  }
  const lower = filename.toLowerCase()
  return lower.endsWith(".html") || lower.endsWith(".htm")
}

function buildResizeBridgeScript(token: string): string {
  const safeToken = JSON.stringify(token)
  return `<script>(function(){var token=${safeToken};var last=0;var raf=0;function measure(){raf=0;var d=document.documentElement;var b=document.body;var h=Math.ceil(Math.max(b?b.scrollHeight:0,b?b.offsetHeight:0,d?d.scrollHeight:0));if(h>0&&Math.abs(h-last)>1){last=h;try{window.parent.postMessage({type:"${HTML_RESIZE_MESSAGE_TYPE}",token:token,height:h},"*")}catch(_){}}}function schedule(){if(!raf){raf=requestAnimationFrame(measure)}}window.addEventListener("load",schedule);if(typeof ResizeObserver!=="undefined"){new ResizeObserver(schedule).observe(document.documentElement);if(document.body){new ResizeObserver(schedule).observe(document.body)}}if(typeof MutationObserver!=="undefined"){new MutationObserver(schedule).observe(document.documentElement,{childList:true,subtree:true,attributes:true})}schedule()})();</script>`
}

/**
 * Wraps or augments an HTML document with a strict offline CSP meta tag and an
 * optional `postMessage` resize observer bridge for sandboxed `<iframe srcDoc>`.
 */
export function buildSandboxedHtmlDocument(
  rawHtml: string,
  options: { resizeToken?: string } = {},
): string {
  const cspMeta = `<meta http-equiv="Content-Security-Policy" content="${STRICT_HTML_PREVIEW_CSP}">`
  const resizeScript = options.resizeToken ? buildResizeBridgeScript(options.resizeToken) : ""

  let doc = rawHtml
  const headOpen = /<head\b[^>]*>/i.exec(doc)
  if (headOpen) {
    const insertAt = headOpen.index + headOpen[0].length
    doc = `${doc.slice(0, insertAt)}\n${cspMeta}\n${doc.slice(insertAt)}`
  } else {
    const htmlOpen = /<html\b[^>]*>/i.exec(doc)
    if (htmlOpen) {
      const insertAt = htmlOpen.index + htmlOpen[0].length
      doc = `${doc.slice(0, insertAt)}\n<head><meta charset="utf-8">${cspMeta}</head>\n${doc.slice(insertAt)}`
    } else {
      doc = `<!DOCTYPE html>\n<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">${cspMeta}</head><body>\n${doc}\n</body></html>`
    }
  }

  if (resizeScript) {
    const bodyClose = /<\/body>/i.exec(doc)
    if (bodyClose) {
      doc = `${doc.slice(0, bodyClose.index)}\n${resizeScript}\n${doc.slice(bodyClose.index)}`
    } else {
      doc = `${doc}\n${resizeScript}`
    }
  }

  return doc
}
