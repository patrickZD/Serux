import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { initI18n } from "../i18n";
import type { EndpointOption } from "./api";
import { ModelPicker } from "./ModelPicker";

const OPTIONS: EndpointOption[] = [
  { id: "a", name: "Lab", model: "qwen-1", protocol: "openai", analysisOnly: false },
  { id: "b", name: "Lab", model: "qwen-2", protocol: "openai", analysisOnly: false },
  { id: "c", name: "Lab", model: "qwen-3", protocol: "openai", analysisOnly: false },
];

beforeEach(async () => {
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});
afterEach(cleanup);

const lit = () => [...document.querySelectorAll("[data-lit]")];

function open() {
  render(
    <ModelPicker options={OPTIONS} current={OPTIONS[1] ?? null} open disabled={false}
      onOpenChange={() => undefined} onPick={() => undefined} />,
  );
  return within(screen.getByRole("listbox"));
}

// Exactly one row carries the highlight; the chosen model is bold only (user feedback 2026-12-10).
describe("model list highlight", () => {
  it("starts with the chosen model as the one lit row", () => {
    const list = open();
    expect(lit()).toHaveLength(1);
    expect(lit()[0]).toBe(list.getByText("qwen-2").closest("[role=option]"));
  });

  it("moves the single lit row with the pointer", () => {
    const list = open();
    fireEvent.mouseEnter(list.getByText("qwen-3").closest("[role=option]") as HTMLElement);
    expect(lit()).toHaveLength(1);
    expect(lit()[0]).toBe(list.getByText("qwen-3").closest("[role=option]"));
    fireEvent.mouseEnter(list.getByText("qwen-1").closest("[role=option]") as HTMLElement);
    expect(lit()).toHaveLength(1);
    expect(lit()[0]).toBe(list.getByText("qwen-1").closest("[role=option]"));
  });

  it("keeps the last lit row when the pointer leaves the list", () => {
    const list = open();
    const row = list.getByText("qwen-3").closest("[role=option]") as HTMLElement;
    fireEvent.mouseEnter(row);
    fireEvent.mouseLeave(row);
    expect(lit()).toEqual([row]);
  });
});
