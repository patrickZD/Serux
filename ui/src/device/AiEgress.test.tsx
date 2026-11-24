import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { EndpointView } from "../settings/endpointsApi";
import { AiEgress } from "./AiEgress";

function endpoint(id: string, location: "cloud" | "private", isDefault = false): EndpointView {
  return {
    id,
    name: `Name ${id}`,
    protocol: "anthropic",
    baseUrl: "https://example.invalid",
    model: "m",
    location,
    hasKey: true,
    effort: null,
    proxy: null,
    contextTokens: null,
    tools: "yes",
    isDefault,
  };
}

const endpoints = [endpoint("cloud-1", "cloud", true), endpoint("lab", "private")];

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(() => cleanup());

function show(value: string | null = null) {
  const onChange = vi.fn();
  const view = render(<AiEgress endpoint={value} endpoints={endpoints} onChange={onChange} />);
  return { onChange, container: view.container };
}

describe("AiEgress", () => {
  it("is a section named AI egress", () => {
    show();

    expect(screen.getByRole("group", { name: "AI egress" })).toBeTruthy();
  });

  it("offers the default and every endpoint, and reports a choice", () => {
    const { onChange } = show();
    const select = screen.getByLabelText("Endpoint") as HTMLSelectElement;

    expect(Array.from(select.options).map((o) => o.value)).toEqual(["", "cloud-1", "lab"]);
    fireEvent.change(select, { target: { value: "lab" } });
    expect(onChange).toHaveBeenLastCalledWith("lab");

    fireEvent.change(select, { target: { value: "" } });
    expect(onChange).toHaveBeenLastCalledWith(null);
  });

  // DESIGN.md 3.7 and 4.11 (2026-11-24): only the endpoint is left.
  it("shows only the endpoint: no cloud notice, no redaction switches, no custom words", () => {
    const { container } = show("cloud-1");

    expect(screen.queryByText(/leaves this computer/i)).toBeNull();
    expect(screen.queryAllByRole("checkbox")).toHaveLength(0);
    expect(container.querySelectorAll("input")).toHaveLength(0);
    expect(container.querySelectorAll("select")).toHaveLength(1);
  });

  // The section once carried the AI sidebar's root class, whose fixed width
  // (440 px, or the sidebar's own width) made it wider than the 400 px dialog.
  it("uses none of the AI sidebar's classes, so it is as wide as the dialog", () => {
    const { container } = show();
    const classes = [...container.querySelectorAll("[class]")].flatMap((e) => [...e.classList]);

    expect(classes.filter((c) => c === "srx-ai" || /^srx-ai(__|--)/.test(c))).toEqual([]);
    expect(classes).toContain("srx-nf__group");
  });
});
