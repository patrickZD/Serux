import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { DirExported, ExportApi, ExportSession, LogExported } from "./api";
import { ExportDialog } from "./ExportDialog";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const session = (over: Partial<ExportSession> = {}): ExportSession => ({
  sessionName: "20261120-083000-thor-abcdef",
  deviceId: "thor",
  deviceName: "Thor board",
  startedAt: "2026-11-20T00:30:00Z",
  inUse: false,
  connections: [
    { id: "ssh:x", kind: "ssh", displayName: "10.0.0.5", defaultFileName: "thor_x_20261120-083000.log" },
  ],
  ...over,
});

const other = (): ExportSession =>
  session({
    sessionName: "20261119-090000-n60-aaaaaa",
    deviceId: "n60",
    deviceName: "N60 board",
    startedAt: "2026-11-19T01:00:00Z",
    connections: [{ id: "com:y", kind: "serial", displayName: "COM5", defaultFileName: "n60_y_20261119-090000.log" }],
  });

const logDone = (over: Partial<LogExported> = {}): LogExported => ({
  fileName: "out.log",
  lines: 12,
  droppedPartialTail: false,
  ...over,
});

const dirDone = (over: Partial<DirExported> = {}): DirExported => ({
  folderName: "20261120-083000-thor-abcdef",
  files: 4,
  bytes: 2048,
  ...over,
});

const setup = (over: Partial<ExportApi> = {}, props: { initialDeviceId?: string } = {}) => {
  const api: ExportApi = {
    list: vi.fn(async () => [session(), other()]),
    textLog: vi.fn(async () => logDone()),
    sessionDir: vi.fn(async () => dirDone()),
    ...over,
  };
  const onClose = vi.fn();
  render(<ExportDialog api={api} onClose={onClose} {...props} />);
  return { api, onClose };
};

describe("ExportDialog listing", () => {
  it("is a modal dialog, with the focus on its close button", async () => {
    setup();
    await screen.findByText("Thor board");

    const dialog = screen.getByRole("dialog", { name: "Export session log" });
    expect(dialog.getAttribute("aria-modal")).toBe("true");
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Close" }));
  });

  it("lists the sessions with the device name and the start time in Beijing time", async () => {
    setup();

    expect(await screen.findByText("Thor board")).toBeTruthy();
    expect(screen.getByText("N60 board")).toBeTruthy();
    // 00:30 UTC is 08:30 in Beijing.
    expect(screen.getByText("2026-11-20 08:30:00")).toBeTruthy();
  });

  it("chooses the newest session at first", async () => {
    setup();
    await screen.findByText("Thor board");

    const [first, second] = screen.getAllByRole("radio") as HTMLInputElement[];
    expect(first?.checked).toBe(true);
    expect(second?.checked).toBe(false);
  });

  it("chooses the session of the tab that was open, when it has one", async () => {
    setup({}, { initialDeviceId: "n60" });
    await screen.findByText("Thor board");

    const [first, second] = screen.getAllByRole("radio") as HTMLInputElement[];
    expect(first?.checked).toBe(false);
    expect(second?.checked).toBe(true);
  });

  it("says there is nothing to export when there are no sessions", async () => {
    setup({ list: vi.fn(async () => []) });

    expect(await screen.findByText("There are no session records to export yet.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Copy the whole/ })).toBeNull();
  });

  it("says why when the list cannot be read", async () => {
    setup({ list: vi.fn(async () => Promise.reject({ message: "could not export the record" })) });

    expect(await screen.findByText("could not export the record")).toBeTruthy();
  });

  it("shows a wait mark while it reads", () => {
    setup({ list: vi.fn(() => new Promise<ExportSession[]>(() => {})) });

    expect(screen.getByText("Loading sessions…")).toBeTruthy();
  });

  it("reads the list once, not on every redraw", async () => {
    const p = setup();
    await screen.findByText("Thor board");

    fireEvent.click(screen.getAllByRole("radio")[1] as HTMLElement);

    expect(p.api.list).toHaveBeenCalledTimes(1);
  });

  it("ignores a list that arrives after the dialog was closed", async () => {
    let answer: (l: ExportSession[]) => void = () => {};
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    const view = render(
      <ExportDialog
        api={{ list: () => new Promise((r) => (answer = r)), textLog: vi.fn(), sessionDir: vi.fn() }}
        onClose={vi.fn()}
      />,
    );
    view.unmount();

    answer([session()]);
    await Promise.resolve();

    expect(error).not.toHaveBeenCalled();
    error.mockRestore();
  });

  it("shows names as text, never as markup (RL-15)", async () => {
    setup({
      list: vi.fn(async () => [
        session({
          deviceName: "<img src=x onerror=alert(1)>",
          connections: [
            { id: "ssh:x", kind: "ssh", displayName: "<b>host</b>", defaultFileName: "a.log" },
          ],
        }),
      ]),
    });
    await screen.findByText("<img src=x onerror=alert(1)>");

    expect(document.querySelector("img")).toBeNull();
    expect(document.querySelector("b")).toBeNull();
  });

  it("closes on Escape and on the close button", async () => {
    const p = setup();
    await screen.findByText("Thor board");

    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    fireEvent.click(screen.getByRole("button", { name: "Close" }));

    expect(p.onClose).toHaveBeenCalledTimes(2);
  });
});

describe("ExportDialog session choice", () => {
  it("offers one text log button per connection of the chosen session", async () => {
    setup();
    await screen.findByText("Thor board");

    expect(screen.getByRole("button", { name: "Text log of 10.0.0.5…" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Text log of COM5…" })).toBeNull();

    fireEvent.click(screen.getAllByRole("radio")[1] as HTMLElement);

    expect(screen.getByRole("button", { name: "Text log of COM5…" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Text log of 10.0.0.5…" })).toBeNull();
  });

  it("warns that a session still being recorded is exported as it is now", async () => {
    setup({ list: vi.fn(async () => [session({ inUse: true })]) });

    expect(await screen.findByText(/still being recorded/)).toBeTruthy();
  });

  it("does not warn for a session that is finished", async () => {
    setup();
    await screen.findByText("Thor board");

    expect(screen.queryByText(/still being recorded/)).toBeNull();
  });

  it("says a session has no connection record, and still offers the folder", async () => {
    setup({ list: vi.fn(async () => [session({ connections: [] })]) });

    expect(await screen.findByText("This session has no connection record.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Copy the whole session folder…" })).toBeTruthy();
  });
});

describe("ExportDialog text log", () => {
  const logButton = () => screen.getByRole("button", { name: "Text log of 10.0.0.5…" });

  it("asks for the session, the connection and the default file name, and nothing like a path", async () => {
    const p = setup();
    await screen.findByText("Thor board");

    fireEvent.click(logButton());

    await waitFor(() => expect(p.api.textLog).toHaveBeenCalledTimes(1));
    expect(p.api.textLog).toHaveBeenCalledWith(
      "20261120-083000-thor-abcdef",
      "ssh:x",
      "thor_x_20261120-083000.log",
    );
  });

  it("says what was saved, by file name and line count", async () => {
    setup();
    await screen.findByText("Thor board");

    fireEvent.click(logButton());

    expect(await screen.findByText("Saved out.log (12 lines).")).toBeTruthy();
  });

  it("says nothing when the person closed the save dialog", async () => {
    const p = setup({ textLog: vi.fn(async () => null) });
    await screen.findByText("Thor board");

    fireEvent.click(logButton());
    await waitFor(() => expect(p.api.textLog).toHaveBeenCalled());

    await waitFor(() => expect((logButton() as HTMLButtonElement).disabled).toBe(false));
    expect(screen.queryByRole("status")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("says a cut-off last line was left out", async () => {
    setup({ textLog: vi.fn(async () => logDone({ droppedPartialTail: true })) });
    await screen.findByText("Thor board");

    fireEvent.click(logButton());

    expect((await screen.findByRole("status")).textContent).toContain("was cut off");
  });

  it("does not mention a cut-off line when there was none", async () => {
    setup();
    await screen.findByText("Thor board");

    fireEvent.click(logButton());

    expect((await screen.findByRole("status")).textContent).not.toContain("cut off");
  });

  it("says why it failed, and keeps the dialog usable", async () => {
    setup({ textLog: vi.fn(async () => Promise.reject({ message: "could not export the record" })) });
    await screen.findByText("Thor board");

    fireEvent.click(logButton());

    expect((await screen.findByRole("alert")).textContent).toBe("could not export the record");
    expect((logButton() as HTMLButtonElement).disabled).toBe(false);
  });

  it("keeps the buttons off while an export runs, so it cannot be started twice", async () => {
    let finish: (l: LogExported | null) => void = () => {};
    const p = setup({ textLog: vi.fn(() => new Promise<LogExported | null>((r) => (finish = r))) });
    await screen.findByText("Thor board");

    fireEvent.click(logButton());
    fireEvent.click(logButton());

    expect((logButton() as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: "Copy the whole session folder…" }) as HTMLButtonElement).disabled).toBe(true);
    await act(async () => finish(logDone()));
    expect(p.api.textLog).toHaveBeenCalledTimes(1);
  });

  it("forgets the earlier result when the next export fails", async () => {
    const textLog = vi
      .fn()
      .mockResolvedValueOnce(logDone())
      .mockRejectedValueOnce({ message: "could not export the record" });
    setup({ textLog });
    await screen.findByText("Thor board");
    fireEvent.click(logButton());
    await screen.findByText("Saved out.log (12 lines).");

    fireEvent.click(logButton());

    await screen.findByRole("alert");
    expect(screen.queryByText("Saved out.log (12 lines).")).toBeNull();
  });

  it("forgets the result when another session is chosen", async () => {
    setup();
    await screen.findByText("Thor board");
    fireEvent.click(logButton());
    await screen.findByText("Saved out.log (12 lines).");

    fireEvent.click(screen.getAllByRole("radio")[1] as HTMLElement);

    expect(screen.queryByText("Saved out.log (12 lines).")).toBeNull();
  });
});

describe("ExportDialog session folder", () => {
  const folderButton = () => screen.getByRole("button", { name: "Copy the whole session folder…" });

  it("asks for the session only", async () => {
    const p = setup();
    await screen.findByText("Thor board");

    fireEvent.click(folderButton());

    await waitFor(() => expect(p.api.sessionDir).toHaveBeenCalledWith("20261120-083000-thor-abcdef"));
  });

  it("says what was copied, by folder name, file count and size", async () => {
    setup();
    await screen.findByText("Thor board");

    fireEvent.click(folderButton());

    expect(
      await screen.findByText("Copied the session to the folder 20261120-083000-thor-abcdef (4 files, 2.0 KB)."),
    ).toBeTruthy();
  });

  it("says nothing when the person closed the folder dialog", async () => {
    setup({ sessionDir: vi.fn(async () => null) });
    await screen.findByText("Thor board");

    fireEvent.click(folderButton());

    await waitFor(() => expect((folderButton() as HTMLButtonElement).disabled).toBe(false));
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("says why it failed", async () => {
    setup({ sessionDir: vi.fn(async () => Promise.reject({ message: "that place cannot be used for the export" })) });
    await screen.findByText("Thor board");

    fireEvent.click(folderButton());

    expect((await screen.findByRole("alert")).textContent).toBe("that place cannot be used for the export");
  });
});
