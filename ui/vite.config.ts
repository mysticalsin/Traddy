import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

const port = Number(process.env.UI_PORT ?? 5173);
const api = process.env.TRADDY_API ?? "http://127.0.0.1:4870";

export default defineConfig({
  base: "./",
  plugins: [react()],
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  server: { port, strictPort: true, proxy: { "/api": api } },
  preview: { port },
  // Pages in a sandboxed frame refuse module workers made from text but accept classic ones.
  worker: { format: process.env.VITE_EMBED_ENGINE === "1" ? "iife" : "es" },
  build: { target: "es2022", chunkSizeWarningLimit: 900 },
});
