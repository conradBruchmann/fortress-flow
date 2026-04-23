/// <reference types="vitest" />
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Dev port 27490. Prod: unused — rust-embed serves dist/ from the binary (27489).
export default defineConfig({
  plugins: [react()],
  server: {
    port: 27490,
    strictPort: true,
    proxy: {
      "/api": "http://127.0.0.1:27489",
      "/ws": {
        target: "ws://127.0.0.1:27489",
        ws: true,
      },
    },
  },
  build: {
    outDir: "dist",
    emptyOutDir: true,
  },
  test: {
    environment: "node",
    include: ["src/**/*.test.{ts,tsx}"],
  },
});
