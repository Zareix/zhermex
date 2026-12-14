#!/usr/bin/env bun
/**
 * Generates self-contained offline WKWebView HTML renderers for the native iOS app
 * from the workspace's pinned `pele` (Mermaid) and `katex` (LaTeX) packages.
 *
 * Usage: bun mobile/scripts/build-renderers.mjs
 */

import { mkdirSync, readFileSync, writeFileSync } from "node:fs"
import { dirname, resolve } from "node:path"
import { fileURLToPath } from "node:url"

const __dirname = dirname(fileURLToPath(import.meta.url))
const repoRoot = resolve(__dirname, "../..")
const outDir = resolve(repoRoot, "mobile/ios/Zhermex/Resources")
mkdirSync(outDir, { recursive: true })

function readNodeModule(relPath) {
  return readFileSync(resolve(repoRoot, "node_modules", relPath), "utf8")
}

function inlineKatexFonts(katexCss) {
  const fontsDir = resolve(repoRoot, "node_modules/katex/dist/fonts")
  return katexCss.replace(
    /src:url\(fonts\/([^)]+\.woff2)\)\s*format\("woff2"\)(?:,url\([^)]+\)\s*format\("[^"]+"\))*/g,
    (_match, fontName) => {
      const data = readFileSync(resolve(fontsDir, fontName)).toString("base64")
      return `src:url("data:font/woff2;base64,${data}") format("woff2")`
    },
  )
}

function escapeInlineScript(js) {
  return js.replace(/<\/script/gi, "<\\/script")
}

function escapeInlineStyle(css) {
  return css.replace(/<\/style/gi, "<\\/style")
}

const peleJs = escapeInlineScript(readNodeModule("pele/dist/pele.global.js"))
const katexJs = escapeInlineScript(readNodeModule("katex/dist/katex.min.js"))
const katexCss = escapeInlineStyle(inlineKatexFonts(readNodeModule("katex/dist/katex.min.css")))

const mermaidHtml = `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0, maximum-scale=1.0, user-scalable=no">
<style>
  :root {
    --pele-bg: #FFFFFF;
    --pele-fg: #1C1917;
    --pele-fg-on-dark: #FAFAF9;
    --pele-fg-on-light: #1C1917;
    --pele-muted: #78716C;
    --pele-line: #57534E;
    --pele-surface: #F5F5F4;
    --pele-surface-alt: #EDEAE7;
    --pele-border: #D6D3D1;
    --pele-accent: #0E7490;
    --pele-error: #B91C1C;
    --pele-critical: #B91C1C;
    --pele-font: -apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif;
    --pele-font-mono: ui-monospace, SFMono-Regular, Menlo, monospace;
    --pele-radius: 8px;
    --pele-series-1: #2DD4BF;
    --pele-series-2: #14B8A6;
    --pele-series-3: #0D9488;
    --pele-series-4: #0F766E;
    --pele-series-5: #115E59;
  }
  html.dark {
    --pele-bg: #1C1917;
    --pele-fg: #FAFAF9;
    --pele-muted: #A8A29E;
    --pele-line: #A8A29E;
    --pele-surface: #292524;
    --pele-surface-alt: #221F1D;
    --pele-border: #44403C;
    --pele-accent: #22D3EE;
    --pele-error: #F87171;
    --pele-critical: #F87171;
  }
  * { box-sizing: border-box; }
  html, body {
    margin: 0;
    padding: 0;
    width: 100%;
    background: var(--pele-bg);
    color: var(--pele-fg);
    font-family: var(--pele-font);
    -webkit-text-size-adjust: 100%;
    overflow: hidden;
  }
  html.interactive, html.interactive body {
    height: 100%;
  }
  #root {
    width: 100%;
    padding: 12px;
    background: var(--pele-bg);
  }
  html.interactive #root {
    height: 100%;
    padding: 16px;
    position: relative;
  }
  #root > svg {
    display: block;
    margin: 0 auto;
    max-width: 100%;
    height: auto;
  }
  .pele-managed .pele-error {
    display: none !important;
  }
</style>
</head>
<body>
<div id="root" class="pele pele-managed"></div>
<script>${peleJs}</script>
<script>
(function () {
  var root = document.getElementById("root");
  var mounted = null;
  var lastHeight = 0;

  function post(payload) {
    try {
      if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.zhermexMermaid) {
        window.webkit.messageHandlers.zhermexMermaid.postMessage(payload);
      }
    } catch (_) {}
  }

  function formatError(err) {
    if (!err) return "Failed to render diagram";
    var msg = (err.message ? String(err.message) : String(err)).split("\\n")[0].trim();
    if (typeof err.line === "number" && err.line > 0 && !/\\bline\\s+\\d+\\b/i.test(msg)) {
      return "Line " + err.line + ": " + msg;
    }
    return msg || "Failed to render diagram";
  }

  function reportHeight(force) {
    if (document.documentElement.classList.contains("interactive")) return;
    var h = Math.ceil(root.getBoundingClientRect().height);
    if (h > 0 && (force || Math.abs(h - lastHeight) > 1)) {
      lastHeight = h;
      post({ status: "resize", height: h });
    }
  }

  if (typeof ResizeObserver !== "undefined") {
    new ResizeObserver(function () { reportHeight(false); }).observe(root);
  }

  window.zhermexRenderMermaid = function (payload) {
    var code = (payload && typeof payload.code === "string") ? payload.code : "";
    var dark = Boolean(payload && payload.dark);
    var interactive = Boolean(payload && payload.interactive);

    document.documentElement.classList.toggle("dark", dark);
    document.documentElement.classList.toggle("interactive", interactive);

    if (mounted) {
      try { mounted.destroy(); } catch (_) {}
      mounted = null;
    }
    root.innerHTML = "";
    lastHeight = 0;

    try {
      if (interactive) {
        mounted = pele.mount(root, code, {
          zoom: { always: true, maxScale: 6 },
          linkRel: "noopener noreferrer nofollow",
          onRender: function (res) {
            post({
              status: "ok",
              diagramType: res && res.type ? String(res.type) : "",
              height: 0
            });
          },
          onError: function (err) {
            post({ status: "error", message: formatError(err) });
          }
        });
      } else {
        var result = pele.render(code, { linkRel: "noopener noreferrer nofollow" });
        root.innerHTML = result.svg;
        var svg = root.querySelector("svg");
        if (svg) {
          svg.removeAttribute("height");
          svg.style.maxWidth = "100%";
          svg.style.height = "auto";
        }
        requestAnimationFrame(function () {
          var h = Math.ceil(root.getBoundingClientRect().height);
          lastHeight = h;
          post({
            status: "ok",
            diagramType: result.type ? String(result.type) : "",
            height: h
          });
        });
      }
    } catch (err) {
      post({ status: "error", message: formatError(err) });
    }
  };

  post({ status: "ready" });
})();
</script>
</body>
</html>
`

const mathHtml = `<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0, maximum-scale=1.0, user-scalable=no">
<style>${katexCss}</style>
<style>
  :root {
    --fg: #1C1917;
    --muted: #78716C;
    --link: #2563EB;
    --code-bg: #E7E5E4;
    --code-fg: #1C1917;
    --error: #B91C1C;
  }
  html.dark {
    --fg: #FAFAF9;
    --muted: #A8A29E;
    --link: #60A5FA;
    --code-bg: #292524;
    --code-fg: #F5F5F4;
    --error: #F87171;
  }
  * { box-sizing: border-box; }
  html, body {
    margin: 0;
    padding: 0;
    width: 100%;
    background: transparent;
    color: var(--fg);
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", sans-serif;
    -webkit-text-size-adjust: 100%;
    overflow-x: hidden;
    overflow-y: hidden;
  }
  #root {
    width: 100%;
    color: var(--fg);
  }
  .math-block {
    overflow-x: auto;
    overflow-y: hidden;
    -webkit-overflow-scrolling: touch;
    padding: 8px 4px;
    text-align: center;
  }
  .math-block .katex-display {
    margin: 0;
  }
  .math-paragraph {
    line-height: 1.45;
    overflow-wrap: anywhere;
    word-break: break-word;
  }
  .math-paragraph code {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 0.88em;
    background: var(--code-bg);
    color: var(--code-fg);
    padding: 1px 4px;
    border-radius: 4px;
  }
  .math-paragraph a {
    color: var(--link);
    text-decoration: underline;
  }
  .katex {
    font-size: 1.05em;
  }
</style>
</head>
<body>
<div id="root"></div>
<script>${katexJs}</script>
<script>
(function () {
  var root = document.getElementById("root");
  var lastHeight = 0;

  function post(payload) {
    try {
      if (window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.zhermexMath) {
        window.webkit.messageHandlers.zhermexMath.postMessage(payload);
      }
    } catch (_) {}
  }

  function reportHeight(force) {
    var h = Math.ceil(root.getBoundingClientRect().height);
    if (h > 0 && (force || Math.abs(h - lastHeight) > 1)) {
      lastHeight = h;
      post({ status: "ok", height: h });
    }
  }

  function scheduleMeasure() {
    requestAnimationFrame(function () { reportHeight(true); });
    if (document.fonts && document.fonts.ready) {
      document.fonts.ready.then(function () { reportHeight(false); });
    }
  }

  if (typeof ResizeObserver !== "undefined") {
    new ResizeObserver(function () { reportHeight(false); }).observe(root);
  }

  function isSafeHref(url) {
    if (typeof url !== "string") return false;
    var lower = url.trim().toLowerCase();
    return lower.startsWith("http://") || lower.startsWith("https://") || lower.startsWith("mailto:");
  }

  function renderLatex(tex, displayMode) {
    return katex.renderToString(tex, {
      displayMode: displayMode,
      throwOnError: false,
      strict: "ignore",
      errorColor: "var(--error)"
    });
  }

  window.zhermexRenderMathBlock = function (payload) {
    var latex = (payload && typeof payload.latex === "string") ? payload.latex : "";
    var dark = Boolean(payload && payload.dark);
    document.documentElement.classList.toggle("dark", dark);

    root.innerHTML = "";
    lastHeight = 0;

    var wrap = document.createElement("div");
    wrap.className = "math-block";
    try {
      wrap.innerHTML = renderLatex(latex, true);
    } catch (_) {
      wrap.textContent = latex;
    }
    root.appendChild(wrap);
    scheduleMeasure();
  };

  window.zhermexRenderInlineMath = function (payload) {
    var runs = (payload && Array.isArray(payload.runs)) ? payload.runs : [];
    var dark = Boolean(payload && payload.dark);
    var fontSize = (payload && typeof payload.fontSize === "number") ? payload.fontSize : 17;
    var boldDefault = Boolean(payload && payload.boldDefault);
    var align = (payload && typeof payload.align === "string") ? payload.align : "left";

    document.documentElement.classList.toggle("dark", dark);
    root.innerHTML = "";
    lastHeight = 0;

    var para = document.createElement("div");
    para.className = "math-paragraph";
    para.style.fontSize = fontSize + "px";
    para.style.textAlign = align;
    if (boldDefault) {
      para.style.fontWeight = "700";
    }

    for (var i = 0; i < runs.length; i++) {
      var run = runs[i];
      var node;
      if (run.math) {
        node = document.createElement("span");
        node.className = "math-inline";
        try {
          node.innerHTML = renderLatex(run.text || "", false);
        } catch (_) {
          node.textContent = run.text || "";
        }
      } else if (run.code) {
        node = document.createElement("code");
        node.textContent = run.text || "";
      } else {
        node = document.createElement("span");
        var parts = String(run.text || "").split("\\n");
        for (var p = 0; p < parts.length; p++) {
          if (p > 0) node.appendChild(document.createElement("br"));
          if (parts[p].length > 0) node.appendChild(document.createTextNode(parts[p]));
        }
        if (run.bold) node.style.fontWeight = "700";
        if (run.italic) node.style.fontStyle = "italic";
      }

      if (run.strikethrough) {
        node.style.textDecoration = "line-through";
      }

      if (run.link && isSafeHref(run.link)) {
        var anchor = document.createElement("a");
        anchor.href = run.link;
        anchor.appendChild(node);
        para.appendChild(anchor);
      } else {
        para.appendChild(node);
      }
    }

    root.appendChild(para);
    scheduleMeasure();
  };

  post({ status: "ready" });
})();
</script>
</body>
</html>
`

writeFileSync(resolve(outDir, "mermaid-renderer.html"), mermaidHtml, "utf8")
writeFileSync(resolve(outDir, "math-renderer.html"), mathHtml, "utf8")
console.log(
  `Generated iOS renderers: mermaid-renderer.html (${Math.round(mermaidHtml.length / 1024)} KB), math-renderer.html (${Math.round(mathHtml.length / 1024)} KB)`,
)
