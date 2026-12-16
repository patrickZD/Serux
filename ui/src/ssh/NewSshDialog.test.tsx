import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type { Catalog } from "../device/api";
import { initI18n } from "../i18n";
import type { SshSessionForm } from "./api";
import { NewSshDialog } from "./NewSshDialog";

const catalog: Catalog = {
  devices: [
    { id: "n60-a1d1", name: "N60-A1D1", modelNo: "N60", softwareVersion: null, tags: [] },
    { id: "t80-a3d1", name: "T80-A3D1", modelNo: "T80", softwareVersion: null, tags: [] },
  ],
  tags: [],
  modelSuggestions: [],
  softwareVersionSuggestions: [],
};

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
});

afterEach(cleanup);

describe("NewSshDialog placement", () => {
  it("opens in the middle of the window, not at the top (DESIGN.md 3.1.12)", () => {
    const { container } = render(
      <NewSshDialog
        catalog={catalog}
        takenNames={{}}
        size={{ cols: 80, rows: 24 }}
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
      />,
    );
    expect(container.querySelector(".srx-dialog-backdrop.srx-dialog-backdrop--center")).not.toBeNull();
  });
});

describe("NewSshDialog initial device", () => {
  const start = (initialDeviceId?: string) =>
    render(
      <NewSshDialog
        catalog={catalog}
        takenNames={{}}
        size={{ cols: 80, rows: 24 }}
        initialDeviceId={initialDeviceId}
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
      />,
    );

  it("starts on the device it was asked to", () => {
    start("t80-a3d1");

    expect((screen.getByLabelText("Device") as HTMLSelectElement).value).toBe("t80-a3d1");
  });

  it("starts on the first device when the one asked for is not in the list", () => {
    start("gone");

    expect((screen.getByLabelText("Device") as HTMLSelectElement).value).toBe("n60-a1d1");
  });

  it("starts on the first device when none was asked for", () => {
    start();

    expect((screen.getByLabelText("Device") as HTMLSelectElement).value).toBe("n60-a1d1");
  });
});

function open(
  onSubmit: (form: SshSessionForm) => Promise<void> = vi.fn().mockResolvedValue(undefined),
  over: { takenNames?: Record<string, string[]>; readKey?: () => Promise<string | null> } = {},
) {
  const onCancel = vi.fn();
  render(
    <NewSshDialog
      catalog={catalog}
      takenNames={over.takenNames ?? {}}
      onSubmit={onSubmit}
      onCancel={onCancel}
      size={{ cols: 120, rows: 40 }}
      readKey={over.readKey}
    />,
  );
  return { onSubmit, onCancel };
}

const host = () => screen.getByLabelText("Host") as HTMLInputElement;
const port = () => screen.getByLabelText("Port") as HTMLInputElement;
const user = () => screen.getByLabelText("User") as HTMLInputElement;
const name = () => screen.getByLabelText("Connection name") as HTMLInputElement;
const connect = () => screen.getByRole("button", { name: "Connect" });

/** Choose a key file the way a browser reports it: a change on the file input. */
function chooseFile(name = "id_ed25519") {
  const input = document.querySelector('input[type="file"]') as HTMLInputElement;
  const file = new File(["ignored by the fake reader"], name);
  fireEvent.change(input, { target: { files: [file] } });
}

function fill(h = "192.0.2.10", u = "nvidia") {
  fireEvent.change(host(), { target: { value: h } });
  fireEvent.change(user(), { target: { value: u } });
}

describe("NewSshDialog defaults", () => {
  it("starts on port 22 with password authentication", () => {
    open();

    expect(port().value).toBe("22");
    expect((screen.getByLabelText("Method") as HTMLSelectElement).value).toBe("password");
  });

  it("names the connection after the device, ending in ssh", () => {
    open();

    expect(name().value).toBe("n60-a1d1-ssh");
  });

  it("skips a name already taken and follows the device when it changes", () => {
    open(undefined, { takenNames: { "n60-a1d1": ["n60-a1d1-ssh"] } });
    expect(name().value).toBe("n60-a1d1-ssh-2");

    fireEvent.change(screen.getByLabelText("Device"), { target: { value: "t80-a3d1" } });

    expect(name().value).toBe("t80-a3d1-ssh");
  });

  it("keeps a name the person typed when the device changes", () => {
    open();
    fireEvent.change(name(), { target: { value: "my-board" } });

    fireEvent.change(screen.getByLabelText("Device"), { target: { value: "t80-a3d1" } });

    expect(name().value).toBe("my-board");
  });
});

describe("NewSshDialog submit", () => {
  it("submits the form with a trimmed host and the window size, and no credential", async () => {
    const { onSubmit } = open();
    fill("  192.0.2.10  ", "nvidia");

    fireEvent.click(connect());

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    const form = (onSubmit as ReturnType<typeof vi.fn>).mock.calls[0]![0] as SshSessionForm;
    expect(form).toEqual({
      deviceId: "n60-a1d1",
      connectionName: "n60-a1d1-ssh",
      host: "192.0.2.10",
      port: 22,
      user: "nvidia",
      auth: { kind: "password" },
      cols: 120,
      rows: 40,
    });
    expect(JSON.stringify(form).toLowerCase()).not.toContain("secret");
  });

  it.each([
    ["authFailed", "The server refused this credential."],
    ["unreachable", "Cannot reach the server."],
    ["timedOut", "The server did not respond in time."],
    ["hostKeyChanged", "This host's key changed, so the connection was blocked."],
    ["notPermitted", "The network settings do not allow connecting to this address."],
  ])("says in words why a connection failed with %s", async (kind, message) => {
    const { onSubmit } = open(vi.fn().mockRejectedValue({ kind, message: "from the backend" }));
    fill();

    fireEvent.click(connect());

    await waitFor(() => expect(screen.getByRole("alert").textContent).toBe(message));
    expect(screen.getByRole("alert").textContent).not.toContain("ssh.failed");
    expect(onSubmit).toHaveBeenCalledTimes(1);
  });

  it("shows the generic sentence for a kind it does not know, never the raw text or the key", async () => {
    open(vi.fn().mockRejectedValue({ kind: "somethingNew", message: "raw english from the backend" }));
    fill();

    fireEvent.click(connect());

    await waitFor(() => expect(screen.getByRole("alert").textContent).toBe("The connection failed."));
  });

  it("says nothing was wrong when the person cancelled a question", async () => {
    open(vi.fn().mockRejectedValue({ kind: "cancelled", message: "cancelled" }));
    fill();

    fireEvent.click(connect());

    await waitFor(() => expect((connect() as HTMLButtonElement).disabled).toBe(false));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it.each([
    ["host", () => fill("", "nvidia"), "Enter the host."],
    ["user", () => fill("192.0.2.10", ""), "Enter the user name."],
  ])("refuses an empty %s and says so", (_what, setup, message) => {
    const { onSubmit } = open();
    setup();

    fireEvent.click(connect());

    expect(screen.getByRole("alert").textContent).toBe(message);
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it.each(["0", "65536", "22.5", "abc", "-1", ""])("refuses port %j", (bad) => {
    const { onSubmit } = open();
    fill();
    fireEvent.change(port(), { target: { value: bad } });

    fireEvent.click(connect());

    expect(screen.getByRole("alert").textContent).toBe(
      "Enter a whole number from 1 to 65535 for the port.",
    );
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("refuses a connection name that is invalid or already used", () => {
    const { onSubmit } = open(undefined, { takenNames: { "n60-a1d1": ["taken-one"] } });
    fill();

    fireEvent.change(name(), { target: { value: "Has Space" } });
    fireEvent.click(connect());
    expect(screen.getByRole("alert")).toBeTruthy();

    fireEvent.change(name(), { target: { value: "taken-one" } });
    fireEvent.click(connect());
    expect(screen.getByRole("alert")).toBeTruthy();
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("ignores a second submit in the same tick, before the page redraws", () => {
    // `disabled` only applies after a redraw, so it cannot stop two submits that
    // land together; an in-flight flag has to.
    const onSubmit = vi.fn(() => new Promise<void>(() => {}));
    open(onSubmit);
    fill();
    const form = connect().closest("form") as HTMLFormElement;

    fireEvent.submit(form);
    fireEvent.submit(form);

    expect(onSubmit).toHaveBeenCalledTimes(1);
  });

  it("is busy while connecting and does not submit twice", async () => {
    let finish: () => void = () => {};
    const onSubmit = vi.fn(() => new Promise<void>((done) => (finish = done)));
    open(onSubmit);
    fill();
    // The label changes while it connects, so the button is found by its type.
    const button = () =>
      document.querySelector('button[type="submit"]') as HTMLButtonElement;

    fireEvent.click(button());
    fireEvent.click(button());

    expect(onSubmit).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(button().disabled).toBe(true));
    finish();
    await waitFor(() => expect(button().disabled).toBe(false));
  });

  it("says why a connection failed in words, not the raw message", async () => {
    const onSubmit = vi
      .fn()
      .mockRejectedValue({ kind: "authFailed", message: "raw text from the transport" });
    open(onSubmit);
    fill();

    fireEvent.click(connect());

    await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
    expect(screen.getByRole("alert").textContent).toBe("The server refused this credential.");
  });

  it("shows nothing for a connection the person cancelled", async () => {
    const onSubmit = vi.fn().mockRejectedValue({ kind: "cancelled", message: "cancelled" });
    open(onSubmit);
    fill();

    fireEvent.click(connect());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("has a close button in the header, like the serial dialog", () => {
    const { onCancel } = open();

    fireEvent.click(screen.getByRole("button", { name: "Close" }));

    expect(onCancel).toHaveBeenCalled();
  });

  it("cancels", () => {
    const { onCancel } = open();

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(onCancel).toHaveBeenCalled();
  });
});

describe("NewSshDialog authentication", () => {
  it("offers three methods", () => {
    open();

    const options = Array.from(
      (screen.getByLabelText("Method") as HTMLSelectElement).options,
    ).map((o) => o.value);
    expect(options).toEqual(["password", "publicKey", "keyboardInteractive"]);
  });

  it("asks for a key file only for the key method", () => {
    open();
    expect(screen.queryByText("Key file")).toBeNull();

    fireEvent.change(screen.getByLabelText("Method"), { target: { value: "publicKey" } });

    expect(screen.getByText("Key file")).toBeTruthy();
    expect(screen.getByText("None chosen")).toBeTruthy();
  });

  it("refuses the key method with no key chosen", () => {
    const { onSubmit } = open();
    fill();
    fireEvent.change(screen.getByLabelText("Method"), { target: { value: "publicKey" } });

    fireEvent.click(connect());

    expect(screen.getByRole("alert").textContent).toBe("Choose a private key file.");
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("submits the key text and whether it has a passphrase", async () => {
    const readKey = vi.fn().mockResolvedValue("KEY-TEXT");
    const { onSubmit } = open(undefined, { readKey });
    fill();
    fireEvent.change(screen.getByLabelText("Method"), { target: { value: "publicKey" } });
    chooseFile();
    await waitFor(() => expect(readKey).toHaveBeenCalled());
    await waitFor(() => expect(screen.queryByText("None chosen")).toBeNull());
    fireEvent.click(screen.getByLabelText("The key has a passphrase"));

    fireEvent.click(connect());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    const form = (onSubmit as ReturnType<typeof vi.fn>).mock.calls[0]![0] as SshSessionForm;
    expect(form.auth).toEqual({ kind: "publicKey", keyText: "KEY-TEXT", hasPassphrase: true });
  });

  it("never shows the key text on screen", async () => {
    const readKey = vi.fn().mockResolvedValue("-----BEGIN OPENSSH PRIVATE KEY----- canary-77");
    open(undefined, { readKey });
    fireEvent.change(screen.getByLabelText("Method"), { target: { value: "publicKey" } });
    chooseFile("id_ed25519");
    await waitFor(() => expect(screen.getByText("id_ed25519")).toBeTruthy());

    // The file name is shown; what is inside the file never is.
    expect(document.body.textContent).not.toContain("canary-77");
    expect(document.body.textContent).not.toContain("BEGIN OPENSSH");
  });

  it("reports a key file that cannot be read and keeps none chosen", async () => {
    const readKey = vi.fn().mockRejectedValue(new Error("denied"));
    open(undefined, { readKey });
    fireEvent.change(screen.getByLabelText("Method"), { target: { value: "publicKey" } });

    chooseFile();

    await waitFor(() => expect(screen.getByRole("alert")).toBeTruthy());
    expect(screen.getByRole("alert").textContent).toBe("This file cannot be read.");
    expect(screen.getByText("None chosen")).toBeTruthy();
  });

  it("drops a chosen key when the method changes away from it", async () => {
    const readKey = vi.fn().mockResolvedValue("KEY");
    const { onSubmit } = open(undefined, { readKey });
    fill();
    fireEvent.change(screen.getByLabelText("Method"), { target: { value: "publicKey" } });
    chooseFile();
    await waitFor(() => expect(screen.queryByText("None chosen")).toBeNull());

    fireEvent.change(screen.getByLabelText("Method"), { target: { value: "password" } });
    fireEvent.click(connect());

    await waitFor(() => expect(onSubmit).toHaveBeenCalled());
    const form = (onSubmit as ReturnType<typeof vi.fn>).mock.calls[0]![0] as SshSessionForm;
    expect(form.auth).toEqual({ kind: "password" });
    expect(JSON.stringify(form)).not.toContain("KEY");
  });
});
