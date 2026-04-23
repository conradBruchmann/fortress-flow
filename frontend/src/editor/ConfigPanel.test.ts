// Copyright 2026 BRUCHMANN [TEC] INNOVATION GMBH
// Licensed under the Apache License, Version 2.0 (see LICENSE at project root).

import { describe, expect, it } from "vitest";
import { widgetFor } from "./ConfigPanel";
import type { PropertySchema } from "./nodeCatalog";

const p = (schema: Partial<PropertySchema>): PropertySchema => schema;

describe("widgetFor — schema → widget decision", () => {
  it("enum wins over everything", () => {
    expect(widgetFor("x", p({ type: "string", enum: ["a", "b"] }))).toBe("enum");
    expect(widgetFor("x", p({ type: "integer", enum: [1, 2] }))).toBe("enum");
  });

  it("credential detected by name or hint", () => {
    expect(widgetFor("credential", p({ type: "string" }))).toBe("credential");
    expect(widgetFor("foo", p({ type: "string", "x-ff-widget": "credential" }))).toBe(
      "credential",
    );
  });

  it("x-ff-widget hints pick the right editor", () => {
    expect(widgetFor("url", p({ type: "string", "x-ff-widget": "jinja" }))).toBe(
      "jinja",
    );
    expect(widgetFor("expr", p({ type: "string", "x-ff-widget": "jq" }))).toBe("jq");
    expect(widgetFor("body", p({ "x-ff-widget": "json" }))).toBe("json");
  });

  it("bool / number / integer are picked by type", () => {
    expect(widgetFor("x", p({ type: "boolean" }))).toBe("boolean");
    expect(widgetFor("x", p({ type: "integer" }))).toBe("integer");
    expect(widgetFor("x", p({ type: "number" }))).toBe("number");
  });

  it("format:uri picks the url field", () => {
    expect(widgetFor("x", p({ type: "string", format: "uri" }))).toBe("uri");
  });

  it("objects and arrays fall back to json textarea", () => {
    expect(widgetFor("x", p({ type: "object" }))).toBe("json");
    expect(widgetFor("x", p({ type: "array" }))).toBe("json");
  });

  it("default is plain text", () => {
    expect(widgetFor("x", p({ type: "string" }))).toBe("text");
    expect(widgetFor("x", p({}))).toBe("text");
  });

  it("jinja hint wins over format=uri — user explicitly asked for jinja", () => {
    expect(
      widgetFor("url", p({ type: "string", format: "uri", "x-ff-widget": "jinja" })),
    ).toBe("jinja");
  });
});
