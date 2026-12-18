import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { UpdateChip, noteLines, releaseUrl } from "./UpdateChip";
import type { UpdateInfo } from "./updateApi";
import type { UpdateController, UpdatePhase } from "./useUpdateCheck";

const openExternal = vi.hoisted(() => vi.fn(async () => {}));
vi.mock("../ai/externalLinkApi", () => ({ openExternalUrl: openExternal }));

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  openExternal.mockClear();
});

afterEach(cleanup);

const INFO: UpdateInfo = {
  version: "0.3.2",
  currentVersion: "0.3.1",
  date: "2026-12-09",
  notes: "- Serial port reconnects automatically\n<b>not html</b>",
};

function setup(
  phase: UpdatePhase | null,
  over: { connections?: string[]; hasDraft?: boolean } = {},
) {
  const update: UpdateController = {
    phase,
    show: vi.fn(),
    download: vi.fn(),
    skip: vi.fn(),
    restartNow: vi.fn(async () => {}),
  };
  render(
    <UpdateChip update={update} connections={over.connections ?? []} hasDraft={over.hasDraft ?? false} />,
  );
  return update;
}

describe("UpdateChip offer (DESIGN.md 4.18.3, ADR-0073 D6)", () => {
  it("shows nothing at all when there is no offer", () => {
    const { container } = render(
      <UpdateChip
        update={{ phase: null, show: vi.fn(), download: vi.fn(), skip: vi.fn(), restartNow: vi.fn(async () => {}) }}
        connections={[]}
        hasDraft={false}
      />,
    );
    expect(container.textContent).toBe("");
  });

  it("opens the popover below the chip with version, date, notes as plain text and the four actions", () => {
    setup({ kind: "offer", info: INFO });

    expect(screen.queryByRole("dialog")).toBeNull();
    const chip = screen.getByRole("button", { name: "New 0.3.2" });
    expect(chip.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(chip);

    const pop = screen.getByRole("dialog", { name: "Serux 0.3.2" });
    expect(pop.textContent).toContain("Serux 0.3.2");
    expect(pop.textContent).toContain("Released 2026-12-09, current 0.3.1");
    expect(pop.textContent).toContain("Serial port reconnects automatically");
    expect(pop.textContent).toContain("<b>not html</b>");
    expect(pop.querySelector("b")).toBeNull();
    for (const name of ["Update", "Later", "Skip this version", "Full notes"]) {
      expect(screen.getByRole("button", { name })).toBeTruthy();
    }
  });

  it("Update starts the background download and closes the popover", () => {
    const update = setup({ kind: "offer", info: INFO });
    fireEvent.click(screen.getByRole("button", { name: "New 0.3.2" }));
    fireEvent.click(screen.getByRole("button", { name: "Update" }));

    expect(update.download).toHaveBeenCalledTimes(1);
    expect(update.skip).not.toHaveBeenCalled();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("Later only closes the popover", () => {
    const update = setup({ kind: "offer", info: INFO });
    fireEvent.click(screen.getByRole("button", { name: "New 0.3.2" }));
    fireEvent.click(screen.getByRole("button", { name: "Later" }));

    expect(screen.queryByRole("dialog")).toBeNull();
    expect(update.download).not.toHaveBeenCalled();
    expect(update.skip).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "New 0.3.2" })).toBeTruthy();
  });

  it("Skip this version skips only that version and closes the popover", () => {
    const update = setup({ kind: "offer", info: INFO });
    fireEvent.click(screen.getByRole("button", { name: "New 0.3.2" }));
    fireEvent.click(screen.getByRole("button", { name: "Skip this version" }));

    expect(update.skip).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("Full notes opens the release page in the system browser", () => {
    setup({ kind: "offer", info: INFO });
    fireEvent.click(screen.getByRole("button", { name: "New 0.3.2" }));
    fireEvent.click(screen.getByRole("button", { name: "Full notes" }));

    expect(openExternal).toHaveBeenCalledWith("https://github.com/patrickZD/Serux/releases/tag/v0.3.2");
    expect(releaseUrl("0.3.2")).toBe("https://github.com/patrickZD/Serux/releases/tag/v0.3.2");
  });

  it("Escape closes the popover", () => {
    setup({ kind: "offer", info: INFO });
    fireEvent.click(screen.getByRole("button", { name: "New 0.3.2" }));
    fireEvent.keyDown(window, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("UpdateChip downloading (ADR-0073 D6)", () => {
  it("shows the progress in the chip and is not clickable", () => {
    setup({ kind: "downloading", info: INFO, progress: { downloaded: 620, total: 1000 } });

    expect(screen.queryByRole("button")).toBeNull();
    const status = screen.getByRole("status");
    expect(status.textContent).toContain("Downloading 0.3.2");
    expect(status.textContent).toContain("62%");
    const bar = status.querySelector("i");
    expect(bar?.getAttribute("style")).toContain("width: 62%");
  });

  it("shows downloaded megabytes when the total is unknown", () => {
    setup({
      kind: "downloading",
      info: INFO,
      progress: { downloaded: 3 * 1024 * 1024, total: null },
    });
    expect(screen.getByRole("status").textContent).toContain("Downloaded 3.0 MB");
  });
});

describe("UpdateChip ready (DESIGN.md 4.18.3, ADR-0073 D6, D8)", () => {
  it("lists the connections a restart closes and defaults to update on exit", () => {
    const update = setup(
      { kind: "ready", info: INFO },
      { connections: ["COM5", "n1100-ssh"] },
    );

    const chip = screen.getByRole("button", { name: "Updates after restart" });
    fireEvent.click(chip);

    const pop = screen.getByRole("dialog", { name: "Serux 0.3.2 downloaded" });
    expect(pop.textContent).toContain("Restarting now closes");
    expect(pop.textContent).toContain("COM5");
    expect(pop.textContent).toContain("n1100-ssh");
    expect(pop.textContent).toContain("will be closed");
    expect(screen.getByRole("button", { name: "Update on exit" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Restart now" })).toBeTruthy();
    expect(pop.textContent).toContain("Default");

    fireEvent.click(screen.getByRole("button", { name: "Update on exit" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(update.restartNow).not.toHaveBeenCalled();
  });

  it("says the restart disconnects every serial and SSH session when none is open", () => {
    setup({ kind: "ready", info: INFO }, { connections: [] });
    fireEvent.click(screen.getByRole("button", { name: "Updates after restart" }));
    const pop = screen.getByRole("dialog", { name: "Serux 0.3.2 downloaded" });
    expect(pop.textContent).toContain("Installing restarts Serux and disconnects every serial and SSH session.");
  });

  it("Restart now installs at once when no draft is waiting", () => {
    const update = setup({ kind: "ready", info: INFO });
    fireEvent.click(screen.getByRole("button", { name: "Updates after restart" }));
    fireEvent.click(screen.getByRole("button", { name: "Restart now" }));

    expect(update.restartNow).toHaveBeenCalledTimes(1);
  });

  it("Restart now warns first when a draft is unsent and can be cancelled", () => {
    const update = setup({ kind: "ready", info: INFO }, { hasDraft: true });
    fireEvent.click(screen.getByRole("button", { name: "Updates after restart" }));
    fireEvent.click(screen.getByRole("button", { name: "Restart now" }));

    expect(update.restartNow).not.toHaveBeenCalled();
    expect(screen.getByRole("alert").textContent).toContain("unsent draft");

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.getByRole("button", { name: "Restart now" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Restart now" }));
    fireEvent.click(screen.getByRole("button", { name: "Restart anyway" }));
    expect(update.restartNow).toHaveBeenCalledTimes(1);
  });

  it("closes the popover when the phase changes to downloading", () => {
    const update: UpdateController = {
      phase: { kind: "offer", info: INFO },
      show: vi.fn(),
      download: vi.fn(),
      skip: vi.fn(),
      restartNow: vi.fn(async () => {}),
    };
    const { rerender } = render(<UpdateChip update={update} connections={[]} hasDraft={false} />);
    fireEvent.click(screen.getByRole("button", { name: "New 0.3.2" }));
    expect(screen.getByRole("dialog")).toBeTruthy();

    act(() => {
      rerender(
        <UpdateChip
          update={{ ...update, phase: { kind: "downloading", info: INFO, progress: { downloaded: 0, total: null } } }}
          connections={[]}
          hasDraft={false}
        />,
      );
    });
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});

describe("noteLines", () => {
  it("strips bullet markers and drops empty lines", () => {
    expect(noteLines("- a\n\n* b\n  c  ")).toEqual(["a", "b", "c"]);
    expect(noteLines(null)).toEqual([]);
  });
});
