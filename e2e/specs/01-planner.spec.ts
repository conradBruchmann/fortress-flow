// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * Records a 30-40s screencast: open Fortress Flow, type a sentence into
 * the Chat-Planner, click Plan, watch the LLM produce a validated DAG.
 *
 * Prerequisites:
 *   - Fortress Flow running on 127.0.0.1:27489
 *   - Ollama running with at least one model loaded
 *   - Welcome overlay pre-dismissed OR a fresh DB (see README)
 */

import { test } from "@playwright/test";
import { dismissWelcome, pause } from "./helpers";

test("planner: describe → validated DAG", async ({ page }) => {
  await page.goto("/");
  await dismissWelcome(page);

  // Scroll the planner into view.
  await page
    .locator("#planner-panel")
    .scrollIntoViewIfNeeded();
  await pause(page, 800);

  const input = page.getByPlaceholder(
    /What should the workflow do\?|Was soll/i,
  );
  await input.fill(
    "Ping https://httpbin.org/uuid every minute and log the response.",
  );
  await pause(page, 1200);

  await page.getByRole("button", { name: /^Plan$/ }).click();

  // The planner typically takes 10-60s depending on model. Wait until the
  // "Load into RunPanel" button appears — that's the signal a plan is ready.
  await page
    .getByRole("button", { name: /Load into RunPanel|In RunPanel laden/i })
    .waitFor({ timeout: 120_000 });
  await pause(page, 2000);

  // Show the loaded workflow in the canvas.
  await page
    .getByRole("button", { name: /Load into RunPanel|In RunPanel laden/i })
    .click();
  await pause(page, 3000);
});
