// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

import type { Page } from "@playwright/test";

/** Pretends to be a real user pausing, keeps the video watchable. */
export async function pause(page: Page, ms: number): Promise<void> {
  await page.waitForTimeout(ms);
}

/** Dismisses the first-start welcome overlay by writing to localStorage
 *  and reloading. Keeps the screencasts deterministic. */
export async function dismissWelcome(page: Page): Promise<void> {
  await page.addInitScript(() => {
    window.localStorage.setItem("ff.welcome.seen", "true");
  });
  await page.reload();
  await page.waitForLoadState("domcontentloaded");
}
