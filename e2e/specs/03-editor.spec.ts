// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * Drag-and-drop screencast. Loads the gallery's self-ping sample, then
 * demonstrates: drag a new `log` node from the palette onto the canvas,
 * connect it, click it, edit its message in the right-hand config panel.
 *
 * ~40s. Showcases the editor's primary loop: palette → canvas → config.
 */

import { test } from "@playwright/test";
import { dismissWelcome, pause } from "./helpers";

test("editor: drag, connect, configure", async ({ page }) => {
  await page.goto("/");
  await dismissWelcome(page);

  // Start from a known state — click the minimal `sample` button so the
  // canvas has the 3-node self-ping.
  await page.getByRole("button", { name: /^sample|^Sample$/ }).click();
  await pause(page, 1500);

  // Drag a `log` node from the palette to the canvas. Palette item has the
  // kind as text; React Flow's pane is the drop target.
  const paletteItem = page.locator("text=log").first();
  const pane = page.locator(".react-flow__pane");

  await paletteItem.dragTo(pane, {
    targetPosition: { x: 450, y: 250 },
  });
  await pause(page, 1500);

  // Click the new node to open its config panel.
  await page.locator("text=log_1").first().click();
  await pause(page, 1000);

  // Edit the message.
  const messageField = page
    .locator("label:has-text('message')")
    .locator("..")
    .locator("textarea, input")
    .first();
  await messageField.fill("Hello from the drag-and-drop demo!");
  await pause(page, 2000);
});
