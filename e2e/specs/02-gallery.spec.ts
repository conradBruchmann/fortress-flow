// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * Opens the examples gallery, filters, loads a workflow into the editor.
 * ~20s — the fastest path from "first launch" to "seeing a real DAG".
 */

import { test } from "@playwright/test";
import { dismissWelcome, pause } from "./helpers";

test("examples gallery: pick one, load into editor", async ({ page }) => {
  await page.goto("/");
  await dismissWelcome(page);

  await page
    .getByRole("button", { name: /Examples…|Beispiele…/ })
    .click();
  await pause(page, 1500);

  // Filter down to something visually interesting.
  await page
    .getByPlaceholder(/Search by name|Suche nach Name/i)
    .fill("RAG");
  await pause(page, 1200);

  await page
    .getByRole("button", { name: /Local RAG — chat/i })
    .click();

  // Dialog closes, editor lights up with the workflow.
  await pause(page, 3000);
});
