// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

/**
 * Shell-exec approval flow. Loads a manual workflow with a shell.exec node,
 * starts a run, shows the approval modal, clicks Run, run succeeds.
 *
 * Requires Docker running — the shell.exec sandbox spawns a container.
 * ~30s video.
 */

import { test } from "@playwright/test";
import { dismissWelcome, pause } from "./helpers";

const SHELL_WORKFLOW = JSON.stringify(
  {
    name: "approval-demo",
    nodes: [
      { id: "start", kind: "trigger.manual", config: {} },
      {
        id: "echo",
        kind: "shell.exec",
        config: {
          command: "echo 'ran inside the sandbox'",
          description: "Print a greeting from inside the Docker sandbox",
          image: "alpine:latest",
          timeout_secs: 10,
          memory_mb: 128,
          network: false,
        },
      },
    ],
    edges: [{ from: "start", to: "echo" }],
  },
  null,
  2,
);

test("shell.exec approval flow", async ({ page }) => {
  await page.goto("/");
  await dismissWelcome(page);

  // Open JSON source and paste the demo workflow directly.
  await page.getByText(/View \/ edit JSON source|JSON-Quelle/i).click();
  await pause(page, 800);
  const textarea = page
    .locator("details")
    .locator("textarea")
    .first();
  await textarea.fill(SHELL_WORKFLOW);
  await pause(page, 1200);

  // Start the run.
  await page.getByRole("button", { name: /^Run$|^Ausführen$/ }).click();

  // Wait for the approval modal.
  await page
    .getByRole("heading", { name: /Approval required|Freigabe erforderlich/i })
    .waitFor({ timeout: 20_000 });
  await pause(page, 2500);

  // Approve.
  await page
    .getByRole("button", { name: /^Run$/ })
    .last()
    .click();

  // Wait for the run_finished event to settle.
  await pause(page, 5000);
});
