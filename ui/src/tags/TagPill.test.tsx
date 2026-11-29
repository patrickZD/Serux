import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { TagPill, TagPillRow, MAX_VISIBLE_TAGS } from "./TagPill";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(() => cleanup());

const tag = (id: string, name: string, color = 17) => ({
  id,
  name,
  color,
});

describe("TagPill", () => {
  it("shows the tag name", () => {
    render(<TagPill tag={tag("acme", "ACME")} />);

    expect(screen.getByText("ACME")).toBeTruthy();
  });

  it("takes its colour from the matching --srx-tag variable, never a literal colour", () => {
    const { container } = render(<TagPill tag={tag("acme", "ACME", 180)} />);
    const el = container.firstElementChild as HTMLElement;

    // ADR-0054 A3: the theme gives lightness and chroma, the tag gives the hue in degrees.
    expect(el.style.getPropertyValue("--tc")).toBe("oklch(var(--srx-tag-l) var(--srx-tag-c) 180)");
    // RL-19: no colour value may be written into the component.
    expect(el.getAttribute("style")).not.toMatch(/#[0-9a-f]{3,8}|rgb|hsl/i);
  });

  it("has a remove button only when asked, and it names the tag", () => {
    const onRemove = vi.fn();
    const { rerender } = render(<TagPill tag={tag("acme", "ACME")} />);
    expect(screen.queryByRole("button")).toBeNull();

    rerender(<TagPill tag={tag("acme", "ACME")} onRemove={onRemove} />);
    fireEvent.click(screen.getByRole("button", { name: /ACME/ }));

    expect(onRemove).toHaveBeenCalledWith("acme");
  });
});

describe("TagPillRow", () => {
  const four = [tag("a", "A"), tag("b", "B"), tag("c", "C"), tag("d", "D")];

  it("shows at most three tags", () => {
    expect(MAX_VISIBLE_TAGS).toBe(3);
    render(<TagPillRow tags={four} />);

    expect(screen.getByText("A")).toBeTruthy();
    expect(screen.getByText("C")).toBeTruthy();
    expect(screen.queryByText("D")).toBeNull();
  });

  it("folds the rest into a +N pill", () => {
    render(<TagPillRow tags={[...four, tag("e", "E"), tag("f", "F")]} />);

    expect(screen.getByText("+3")).toBeTruthy();
  });

  it("shows no +N pill for exactly three tags", () => {
    render(<TagPillRow tags={four.slice(0, 3)} />);

    expect(screen.queryByText(/^\+\d+$/)).toBeNull();
  });

  it("lists the hidden tags in the +N pill's tooltip", () => {
    render(<TagPillRow tags={four} />);

    expect(screen.getByText("+1").getAttribute("title")).toBe("D");
  });

  it("shows nothing for an empty list", () => {
    const { container } = render(<TagPillRow tags={[]} />);

    expect(container.textContent).toBe("");
  });

  it("keeps the order it was given", () => {
    const { container } = render(<TagPillRow tags={four.slice(0, 3)} />);

    expect(container.textContent).toBe("ABC");
  });
});
