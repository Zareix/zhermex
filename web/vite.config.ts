import tailwindcss from "@tailwindcss/vite"
import react from "@vitejs/plugin-react"
import { defineConfig } from "vite"

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      "@": new URL("./src", import.meta.url).pathname,
    },
    // The Bun workspace hoists react 19.3.0 (mobile/nitro) at the repo root
    // while web pins ^19.3.1: without dedupe, app code and hoisted packages
    // (tanstack, phosphor…) end up with two different React copies.
    dedupe: ["react", "react-dom"],
  },
  server: {
    port: 5173,
    proxy: {
      "/api": {
        target: "http://127.0.0.1:8787",
        changeOrigin: true,
      },
    },
  },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    rollupOptions: {
      output: {
        // Split heavy, rarely-changing vendors into their own cacheable chunks
        // so the app entry stays small. Order matters: first match wins.
        manualChunks(id) {
          if (!id.includes("node_modules")) return
          if (/node_modules\/(react|react-dom|scheduler)\//.test(id)) return "react-vendor"
          if (id.includes("node_modules/@tanstack/")) return "tanstack"
          if (id.includes("node_modules/@base-ui/")) return "base-ui"
          if (
            /node_modules\/(@streamdown\/math|streamdown|remark-|rehype-|micromark|mdast-|hast-|unified|unist-|vfile|devlop|bail|trough|zwitch|longest-streak|markdown-table|ccount|escape-string-regexp|character-entities|decode-named-character-reference|property-information|space-separated-tokens|comma-separated-tokens|html-url-attributes|marked|remend|katex)/.test(
              id,
            )
          ) {
            return "markdown"
          }
        },
      },
    },
  },
})
