import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { EndpointView } from "../settings/endpointsApi";
import { AiEgress, type AiValue } from "./AiEgress";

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
    compat: null,
    proxy: null,
    fallbacks: null,
    contextTokens: null,
    tools: "yes",
    isDefault,
  };
}

const endpoints = [endpoint("cloud-1", "cloud", true), endpoint("lab", "private")];
const empty: AiValue = { endpoint: null, redactionOff: [], customTerms: [] };

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(() => cleanup());

function show(value: AiValue = empty) {
  const onChange = vi.fn();
  render(<AiEgress value={value} endpoints={endpoints} onChange={onChange} />);
  return onChange;
}

describe("AiEgress", () => {
  it("is a section named AI egress", () => {
    show();

    expect(screen.getByRole("group", { name: "AI egress" })).toBeTruthy();
  });

  it("offers the default and every endpoint, and reports a choice", () => {
    const onChange = show();
    const select = screen.getByLabelText("Endpoint") as HTMLSelectElement;

    expect(Array.from(select.options).map((o) => o.value)).toEqual(["", "cloud-1", "lab"]);
    fireEvent.change(select, { target: { value: "lab" } });

    expect(onChange).toHaveBeenCalledWith({ ...empty, endpoint: "lab" });
  });

  it("warns that data leaves this computer when the endpoint in use is cloud", () => {
    show({ ...empty, endpoint: "cloud-1" });

    expect(screen.getByText(/leaves this computer/i)).toBeTruthy();
  });

  it("applies the warning to the default endpoint when none is chosen", () => {
    show();

    expect(screen.getByText(/leaves this computer/i)).toBeTruthy();
  });

  it("does not warn for a private endpoint", () => {
    show({ ...empty, endpoint: "lab" });

    expect(screen.queryByText(/leaves this computer/i)).toBeNull();
  });

  it("lists six categories, all on by default", () => {
    show();

    const boxes = screen.getAllByRole("checkbox") as HTMLInputElement[];

    expect(boxes).toHaveLength(6);
    expect(boxes.every((b) => b.checked)).toBe(true);
  });

  it("greys out the two categories that cannot be switched off", () => {
    show();

    const locked = ["Credential values", "Private key blocks"];
    for (const name of locked) {
      expect((screen.getByLabelText(name) as HTMLInputElement).disabled).toBe(true);
    }
    expect((screen.getByLabelText("Authorization headers") as HTMLInputElement).disabled).toBe(
      false,
    );
  });

  it("switching a category off reports it, and back on removes it", () => {
    const onChange = show();
    fireEvent.click(screen.getByLabelText("Authorization headers"));
    expect(onChange).toHaveBeenLastCalledWith({ ...empty, redactionOff: ["auth_header"] });

    cleanup();
    const again = show({ ...empty, redactionOff: ["auth_header"] });
    expect((screen.getByLabelText("Authorization headers") as HTMLInputElement).checked).toBe(
      false,
    );
    fireEvent.click(screen.getByLabelText("Authorization headers"));
    expect(again).toHaveBeenLastCalledWith(empty);
  });

  it("adds a custom word with the button or Enter, and ignores blanks and repeats", () => {
    const onChange = show({ ...empty, customTerms: ["falcon"] });
    const input = screen.getByLabelText("Add a custom word") as HTMLInputElement;

    fireEvent.change(input, { target: { value: "  osprey " } });
    fireEvent.click(screen.getByRole("button", { name: "Add word" }));
    expect(onChange).toHaveBeenLastCalledWith({ ...empty, customTerms: ["falcon", "osprey"] });

    onChange.mockClear();
    fireEvent.change(input, { target: { value: "falcon" } });
    fireEvent.keyDown(input, { key: "Enter" });
    fireEvent.change(input, { target: { value: "   " } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(onChange).not.toHaveBeenCalled();
  });

  it("removes a custom word", () => {
    const onChange = show({ ...empty, customTerms: ["falcon", "osprey"] });

    fireEvent.click(screen.getByRole("button", { name: "Remove word falcon" }));

    expect(onChange).toHaveBeenCalledWith({ ...empty, customTerms: ["osprey"] });
  });

  it("tells the user a word inside a host name hides it from network troubleshooting", () => {
    show();

    expect(screen.getByText(/host name or domain/i)).toBeTruthy();
  });
});
