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
    dedupe: ["react", "react-dom", "scheduler"],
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
  },
})
