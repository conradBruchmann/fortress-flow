// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

import { defineConfig, devices } from "@playwright/test";

// Records each spec as WebM into ./output/videos/<spec-name>/. Screencasts
// are intended as docs artifacts, not CI: run with a live Fortress Flow +
// Ollama locally, then convert with `npm run to-mp4` / `to-gif`.
export default defineConfig({
  testDir: "./specs",
  fullyParallel: false,
  workers: 1,
  reporter: "list",
  timeout: 120_000,
  use: {
    baseURL: process.env.FF_BASE_URL ?? "http://127.0.0.1:27489",
    video: {
      mode: "on",
      size: { width: 1280, height: 800 },
    },
    viewport: { width: 1280, height: 800 },
    actionTimeout: 10_000,
    trace: "off",
  },
  outputDir: "./output/raw",
  projects: [
    {
      name: "chromium",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
});
