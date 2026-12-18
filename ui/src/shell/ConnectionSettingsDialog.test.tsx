import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import type { ConnectionSettings } from "./api";
import { ConnectionSettingsDialog } from "./ConnectionSettingsDialog";
import type { SessionView } from "./api";

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

const serialView: SessionView = {
  connectionId: "com:n60-com",
  deviceId: "n60",
  kind: "serial",
  name: "n60-com",
  status: "connected",
  reason: null,
  target: "COM5",
};

const sshView: SessionView = {
  connectionId: "ssh:n60-ssh",
  deviceId: "n60",
  kind: "ssh",
  name: "n60-ssh",
  status: "connected",
  reason: null,
  target: "fae@lab-host.test:22",
};

const serial: ConnectionSettings = {
  kind: "serial",
  port: "COM5",
  baudRate: 115200,
  dataBits: 8,
  parity: "none",
  stopBits: 1,
  flowControl: "none",
  dtrOnOpen: false,
  rtsOnOpen: false,
  newline: "crlf",
  localEcho: false,
  charDelayMs: 0,
  lineDelayMs: 0,
};

const ssh: ConnectionSettings = {
  kind: "ssh",
  host: "lab-host.test",
  port: 22,
  user: "fae",
  auth: "password",
  hasPassphrase: false,
};

const setup = (view: SessionView, settings: ConnectionSettings | null, over = {}) => {
  const props = {
    view,
    deviceName: "N60-A1D1",
    load: vi.fn().mockResolvedValue(settings),
    onApply: vi.fn().mockResolvedValue(undefined),
    onClose: vi.fn(),
    ...over,
  };
  render(<ConnectionSettingsDialog {...props} />);
  return props;
};

describe("ConnectionSettingsDialog: viewing", () => {
  it("shows the serial settings the connection was opened with, without touching the connection", async () => {
    const props = setup(serialView, { ...serial, baudRate: 921600, parity: "even", dataBits: 7 });

    await screen.findByDisplayValue("921600");
    expect((screen.getByLabelText("Parity") as HTMLSelectElement).value).toBe("even");
    expect((screen.getByLabelText("Data bits") as HTMLSelectElement).value).toBe("7");
    expect(screen.getByText("COM5")).toBeTruthy();
    expect(props.onApply).not.toHaveBeenCalled();
    expect(props.onClose).not.toHaveBeenCalled();
  });

  it("shows the SSH host, port and user and the name of the method", async () => {
    setup(sshView, ssh);

    expect(await screen.findByDisplayValue("lab-host.test")).toBeTruthy();
    expect(screen.getByDisplayValue("22")).toBeTruthy();
    expect(screen.getByDisplayValue("fae")).toBeTruthy();
    expect((screen.getByLabelText("Method") as HTMLSelectElement).value).toBe("password");
  });

  it("names the device and the connection and does not let either be edited", async () => {
    setup(serialView, serial);

    await screen.findByDisplayValue("115200");
    expect(screen.getByText("N60-A1D1")).toBeTruthy();
    expect(screen.getByText("n60-com")).toBeTruthy();
    expect(screen.queryByRole("textbox", { name: "Connection name" })).toBeNull();
  });

  it("says so when the backend has no settings for the connection", async () => {
    setup(serialView, null);

    expect(await screen.findByText("The settings of this connection are not available.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Apply" })).toBeNull();
  });
});

describe("ConnectionSettingsDialog: applying", () => {
  it("keeps Apply off until something changed", async () => {
    setup(serialView, serial);
    await screen.findByDisplayValue("115200");

    expect((screen.getByRole("button", { name: "Apply" }) as HTMLButtonElement).disabled).toBe(true);

    fireEvent.change(screen.getByLabelText("Parity"), { target: { value: "odd" } });

    expect((screen.getByRole("button", { name: "Apply" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("asks to disconnect first, and does nothing when the person cancels", async () => {
    const props = setup(serialView, serial);
    await screen.findByDisplayValue("115200");
    fireEvent.change(screen.getByLabelText("Parity"), { target: { value: "odd" } });

    fireEvent.click(screen.getByRole("button", { name: "Apply" }));
    const ask = await screen.findByRole("alertdialog");
    expect(within(ask).getByText(/needs this connection to be disconnected first/i)).toBeTruthy();
    fireEvent.click(within(ask).getByRole("button", { name: "Cancel" }));

    expect(props.onApply).not.toHaveBeenCalled();
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("hands the changed settings over once the person confirms the disconnect", async () => {
    const props = setup(serialView, serial);
    await screen.findByDisplayValue("115200");
    fireEvent.change(screen.getByLabelText("Parity"), { target: { value: "odd" } });

    fireEvent.click(screen.getByRole("button", { name: "Apply" }));
    const ask = await screen.findByRole("alertdialog");
    fireEvent.click(within(ask).getByRole("button", { name: "Disconnect and reconnect" }));

    await waitFor(() => expect(props.onApply).toHaveBeenCalledTimes(1));
    const [sent] = props.onApply.mock.calls[0] as [ConnectionSettings];
    expect(sent).toMatchObject({ kind: "serial", port: "COM5", parity: "odd", baudRate: 115200 });
  });

  it("keeps the window open and says why when the reopen fails", async () => {
    const props = setup(serialView, serial, {
      onApply: vi.fn().mockRejectedValue(new Error("portInUse")),
    });
    await screen.findByDisplayValue("115200");
    fireEvent.change(screen.getByLabelText("Parity"), { target: { value: "odd" } });
    fireEvent.click(screen.getByRole("button", { name: "Apply" }));
    fireEvent.click(within(await screen.findByRole("alertdialog")).getByRole("button", { name: "Disconnect and reconnect" }));

    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toMatch(/disconnected/i);
    expect(props.onClose).not.toHaveBeenCalled();
  });

  it("closes without applying", async () => {
    const props = setup(serialView, serial);
    await screen.findByDisplayValue("115200");

    // The header cross and the footer button both close it.
    const closers = screen.getAllByRole("button", { name: "Close" });
    expect(closers).toHaveLength(2);
    fireEvent.click(closers[1] as HTMLElement);

    expect(props.onClose).toHaveBeenCalledTimes(1);
    expect(props.onApply).not.toHaveBeenCalled();
  });

  it("rejects a baud rate outside the accepted range before asking anything", async () => {
    const props = setup(serialView, serial);
    await screen.findByDisplayValue("115200");
    fireEvent.change(screen.getByLabelText("Baud rate"), { target: { value: "custom" } });
    fireEvent.change(screen.getByLabelText("Custom baud rate"), { target: { value: "10" } });

    fireEvent.click(screen.getByRole("button", { name: "Apply" }));

    expect(await screen.findByRole("alert")).toBeTruthy();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(props.onApply).not.toHaveBeenCalled();
  });
});

describe("ConnectionSettingsDialog: no secret", () => {
  it("has no password, key or passphrase field for SSH", async () => {
    setup(sshView, { ...ssh, auth: "publicKey", hasPassphrase: true });

    await screen.findByDisplayValue("lab-host.test");
    expect(document.querySelector('input[type="password"]')).toBeNull();
    expect(document.querySelector('input[type="file"]')).toBeNull();
    expect(document.body.textContent).not.toMatch(/BEGIN .* PRIVATE KEY/);
  });
});
