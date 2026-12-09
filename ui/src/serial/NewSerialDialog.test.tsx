import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { NewSerialDialog } from "./NewSerialDialog";
import type { Catalog } from "../device/api";
import type { PortView } from "./api";
import type { SavedConnection } from "./rules";

const { api } = vi.hoisted(() => ({ api: { listPorts: vi.fn(), lastSerial: vi.fn() } }));

vi.mock("../tags/TagPicker", () => ({
  TagPicker: ({ onPick }: { onPick: (id: string) => void }) => (
    <button type="button" onClick={() => onPick("globex")}>
      pick globex
    </button>
  ),
}));

vi.mock("./api", async (importOriginal) => {
  const real = await importOriginal<typeof import("./api")>();
  return { ...real, ...api };
});

const ports: PortView[] = [
  { name: "COM3", kind: "other", description: "", vidPid: null, serialNumber: null },
  { name: "COM5", kind: "usb", description: "USB-SERIAL CH340", vidPid: "1A86:7523", serialNumber: "A50285BI" },
  { name: "COM21", kind: "usb", description: "CH340 no serial", vidPid: "1A86:7523", serialNumber: "4" },
];

const catalog: Catalog = {
  devices: [
    { id: "n60-a1d1", name: "N60-A1D1", modelNo: "N60", softwareVersion: null, tags: ["acme"] },
    { id: "t80-a3d1", name: "T80-A3D1", modelNo: "T80", softwareVersion: null, tags: [] },
  ],
  tags: [{ id: "acme", name: "ACME", color: 17, devicesUsing: 1 }],
  modelSuggestions: [],
  softwareVersionSuggestions: [],
};

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  api.listPorts.mockReset();
  api.listPorts.mockResolvedValue(ports);
  api.lastSerial.mockReset();
  api.lastSerial.mockResolvedValue(null);
});

afterEach(() => cleanup());

async function open(
  onSubmit = vi.fn().mockResolvedValue(undefined),
  onCancel = vi.fn(),
  connections: Record<string, SavedConnection[]> = {},
) {
  render(
    <NewSerialDialog
      catalog={catalog}
      connections={connections}
      onSubmit={onSubmit}
      onCancel={onCancel}
    />,
  );
  await screen.findByText("COM5");
  return { onSubmit, onCancel };
}

describe("NewSerialDialog open ports", () => {
  it("marks a port an open connection holds with that connection's name, and leaves it selectable", async () => {
    const onSubmit = vi.fn().mockResolvedValue(undefined);
    render(
      <NewSerialDialog
        catalog={catalog}
        connections={{}}
        openPorts={{ COM5: "n1100-com" }}
        onSubmit={onSubmit}
        onCancel={vi.fn()}
      />,
    );

    const mark = await screen.findByText("Connected: n1100-com");
    const holder = mark.closest("button");
    expect(holder?.textContent).toContain("COM5");
    expect(holder?.hasAttribute("disabled")).toBe(false);
    expect(screen.getAllByText(/Connected:/)).toHaveLength(1);
  });
});

describe("NewSerialDialog port descriptions", () => {
  it("says what kind of port it is when the system gives no description", async () => {
    render(
      <NewSerialDialog
        catalog={catalog}
        connections={{}}
        loadPorts={async () => [
          { name: "COM3", kind: "other", description: "", vidPid: null, serialNumber: null },
          { name: "COM16", kind: "bluetooth", description: "", vidPid: null, serialNumber: null },
        ]}
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
      />,
    );

    expect(await screen.findByText("System serial port")).toBeTruthy();
    expect(screen.getByText("Bluetooth serial")).toBeTruthy();
  });

  it("names the paired device of a Bluetooth port and never says which way the port goes", async () => {
    render(
      <NewSerialDialog
        catalog={catalog}
        connections={{}}
        loadPorts={async () => [
          { name: "COM16", kind: "bluetooth", description: "HC-05", vidPid: null, serialNumber: null },
          { name: "COM3", kind: "bluetooth", description: "", vidPid: null, serialNumber: null },
        ]}
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
      />,
    );

    expect(await screen.findByText("Bluetooth serial · HC-05")).toBeTruthy();
    expect(screen.getByText("Bluetooth serial")).toBeTruthy();
    expect(document.body.textContent).not.toMatch(/incoming|outgoing/i);
  });

  it("adds no explanatory paragraph when a Bluetooth port is picked", async () => {
    render(
      <NewSerialDialog
        catalog={catalog}
        connections={{}}
        loadPorts={async () => [
          { name: "COM5", kind: "usb", description: "CH340", vidPid: "1A86:7523", serialNumber: "A1" },
          { name: "COM16", kind: "bluetooth", description: "HC-05", vidPid: null, serialNumber: null },
        ]}
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
      />,
    );
    await screen.findByText("COM16");
    fireEvent.click(screen.getByText("COM16"));

    expect(screen.queryByText(/paired Bluetooth device/)).toBeNull();
    expect(document.body.textContent).not.toMatch(/try the other one/);
  });

  it("shows the description the adapter gave, not the kind, when there is one", async () => {
    render(
      <NewSerialDialog
        catalog={catalog}
        connections={{}}
        loadPorts={async () => [
          { name: "COM9", kind: "usb", description: "USB-SERIAL CH340", vidPid: "1A86:7523", serialNumber: null },
        ]}
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
      />,
    );

    expect(await screen.findByText("USB-SERIAL CH340")).toBeTruthy();
    expect(screen.queryByText("USB serial")).toBeNull();
  });
});

describe("NewSerialDialog", () => {
  it("lists each port with its description and nothing more", async () => {
    await open();

    expect(screen.getByText("USB-SERIAL CH340")).toBeTruthy();
    expect(screen.queryByText("1A86:7523")).toBeNull();
    expect(screen.queryByText("A50285BI")).toBeNull();
  });

  it("groups the form as the prototype does", async () => {
    await open();

    const headings = screen.getAllByRole("heading", { level: 3 }).map((h) => h.textContent);

    expect(headings).toEqual(["Connection", "Serial port", "Serial settings", "Display", "Send"]);
  });

  it("has no record switch: the session record is always kept", async () => {
    await open();

    expect(screen.queryByLabelText(/record/i)).toBeNull();
  });

  it("starts at 115200 8N1 with no flow control and both control lines low", async () => {
    await open();

    expect((screen.getByLabelText("Baud rate") as HTMLSelectElement).value).toBe("115200");
    expect((screen.getByLabelText("Data bits") as HTMLSelectElement).value).toBe("8");
    expect((screen.getByLabelText("Parity") as HTMLSelectElement).value).toBe("none");
    expect((screen.getByLabelText("Stop bits") as HTMLSelectElement).value).toBe("1");
    expect((screen.getByLabelText("Flow control") as HTMLSelectElement).value).toBe("none");
    expect((screen.getByLabelText(/DTR/) as HTMLInputElement).checked).toBe(false);
    expect((screen.getByLabelText(/RTS/) as HTMLInputElement).checked).toBe(false);
  });

  it("starts with Open disabled and says why through aria-describedby and title", async () => {
    const { onSubmit } = await open();

    const button = screen.getByRole("button", { name: "Open" }) as HTMLButtonElement;
    expect(button.disabled).toBe(true);
    expect(button.title).toBe("Choose a port.");
    const hint = document.getElementById(button.getAttribute("aria-describedby") ?? "");
    expect(hint?.textContent).toBe("Choose a port.");
    fireEvent.click(button);
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("enables Open once a port is chosen and drops the reason", async () => {
    await open();

    fireEvent.click(screen.getByText("COM5"));

    const button = screen.getByRole("button", { name: "Open" }) as HTMLButtonElement;
    expect(button.disabled).toBe(false);
    expect(button.title).toBe("");
    expect(button.getAttribute("aria-describedby")).toBeNull();
  });

  it("still refuses a submit without a chosen port (the check behind the button)", async () => {
    const { onSubmit } = await open();

    const form = screen.getByRole("button", { name: "Open" }).closest("form");
    fireEvent.submit(form as HTMLFormElement);

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("alert").textContent).toContain("Choose a port");
  });

  it("sends the chosen port and the line parameters", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.change(screen.getByLabelText("Baud rate"), { target: { value: "9600" } });
    fireEvent.change(screen.getByLabelText("Parity"), { target: { value: "even" } });
    fireEvent.click(screen.getByLabelText(/DTR/));
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit).toHaveBeenCalledWith({
      deviceId: "n60-a1d1",
      connectionName: "n60-a1d1-com",
      port: "COM5",
      line: {
        baudRate: 9600,
        dataBits: 8,
        parity: "even",
        stopBits: 1,
        flowControl: "none",
        dtrOnOpen: true,
        rtsOnOpen: false,
      },
      display: { mode: "text", charset: "utf8", perLineTimestamp: true },
      send: { newline: "crlf", localEcho: false, charDelayMs: 0, lineDelayMs: 0 },
    });
  });

  it("sends the chosen send settings with the session", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.click(screen.getByRole("button", { name: "CR" }));
    fireEvent.change(screen.getByLabelText("Char delay"), { target: { value: "5" } });
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0]?.[0].send).toEqual({
      newline: "cr",
      localEcho: false,
      charDelayMs: 5,
      lineDelayMs: 0,
    });
  });

  it("accepts a custom baud rate inside the range", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.change(screen.getByLabelText("Baud rate"), { target: { value: "custom" } });
    fireEvent.change(screen.getByLabelText("Custom baud rate"), { target: { value: "74880" } });
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0]?.[0].line.baudRate).toBe(74880);
  });

  it.each(["", "abc", "49", "4000001", "9600.5", "-9600"])(
    "refuses the custom baud rate %j",
    async (text) => {
      const { onSubmit } = await open();

      fireEvent.click(screen.getByText("COM5"));
      fireEvent.change(screen.getByLabelText("Baud rate"), { target: { value: "custom" } });
      fireEvent.change(screen.getByLabelText("Custom baud rate"), { target: { value: text } });
      fireEvent.click(screen.getByRole("button", { name: "Open" }));

      expect(onSubmit).not.toHaveBeenCalled();
      expect(screen.getByRole("alert").textContent).toContain("50");
    },
  );

  it("disables RTS while hardware flow control owns it", async () => {
    await open();

    fireEvent.click(screen.getByLabelText(/RTS/));
    fireEvent.change(screen.getByLabelText("Flow control"), { target: { value: "rtsCts" } });

    const rts = screen.getByLabelText(/RTS/) as HTMLInputElement;
    expect(rts.disabled).toBe(true);
    expect(rts.checked).toBe(false);
  });

  it("words a refusal by its kind and never prints the backend's English text", async () => {
    const onSubmit = vi
      .fn()
      .mockRejectedValue({ kind: "accessDenied", message: "access to the port was denied", blockedBy: null });
    await open(onSubmit);

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("denied access"));
    expect(screen.getByRole("alert").textContent).not.toContain("access to the port was denied");
  });

  it("shows a generic localized sentence for an unknown kind", async () => {
    const onSubmit = vi.fn().mockRejectedValue({ kind: "brandNew", message: "raw english", blockedBy: null });
    await open(onSubmit);

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("did not finish"));
    expect(screen.getByRole("alert").textContent).not.toContain("raw english");
  });

  it("says in Chinese why a port cannot be opened when the UI is Chinese", async () => {
    localStorage.setItem("serux.language", "zh");
    await initI18n({ navigatorLanguages: ["zh-CN"] });
    const onSubmit = vi.fn().mockRejectedValue({
      kind: "portUnavailable",
      message: "the port cannot be opened: it may be in use by another program",
      blockedBy: null,
    });
    render(<NewSerialDialog catalog={catalog} connections={{}} onSubmit={onSubmit} onCancel={vi.fn()} />);
    fireEvent.click(await screen.findByText("COM5"));
    fireEvent.click(screen.getByRole("button", { name: "打开串口" }));

    await waitFor(() => expect(screen.getByRole("alert").textContent).toMatch(/[一-鿿]/));
    expect(screen.getByRole("alert").textContent).not.toContain("the port cannot");
  });

  it("reloads the list on refresh", async () => {
    await open();

    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));

    await waitFor(() => expect(api.listPorts).toHaveBeenCalledTimes(2));
  });

  it("says so when no port is found", async () => {
    api.listPorts.mockResolvedValue([]);
    render(<NewSerialDialog catalog={catalog} connections={{}} onSubmit={vi.fn()} onCancel={vi.fn()} />);

    expect(await screen.findByText("No serial ports found")).toBeTruthy();
  });

  it("has a close button in the header, as figure 7 draws", async () => {
    const { onCancel } = await open();

    fireEvent.click(screen.getByRole("button", { name: "Close" }));

    expect(onCancel).toHaveBeenCalled();
    expect(document.querySelector(".srx-nf__hd svg")).not.toBeNull();
  });

  it("cancels", async () => {
    const { onCancel } = await open();

    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));

    expect(onCancel).toHaveBeenCalled();
  });

  it("starts on the device it was asked to, and names the connection after it", async () => {
    render(
      <NewSerialDialog
        catalog={catalog}
        connections={{}}
        initialDeviceId="t80-a3d1"
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
      />,
    );
    await screen.findByText("COM5");

    expect((screen.getByLabelText("Device") as HTMLSelectElement).value).toBe("t80-a3d1");
    expect((screen.getByLabelText("Connection name") as HTMLInputElement).value).toMatch(/^t80-a3d1/);
  });

  it("starts on the first device when the one asked for is not in the list", async () => {
    render(
      <NewSerialDialog
        catalog={catalog}
        connections={{}}
        initialDeviceId="gone"
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
      />,
    );
    await screen.findByText("COM5");

    expect((screen.getByLabelText("Device") as HTMLSelectElement).value).toBe("n60-a1d1");
  });

  it("starts on the first device and offers its default connection name", async () => {
    await open();

    expect((screen.getByLabelText("Device") as HTMLSelectElement).value).toBe("n60-a1d1");
    expect((screen.getByLabelText("Connection name") as HTMLInputElement).value).toBe("n60-a1d1-com");
  });

  it("counts the connection name up when the device already has one", async () => {
    await open(undefined, undefined, {
      "n60-a1d1": [{ name: "n60-a1d1-com", state: "disconnected" }],
    });

    expect((screen.getByLabelText("Connection name") as HTMLInputElement).value).toBe(
      "n60-a1d1-com-2",
    );
  });

  it("offers a new name when another device is chosen", async () => {
    await open();

    fireEvent.change(screen.getByLabelText("Device"), { target: { value: "t80-a3d1" } });

    expect((screen.getByLabelText("Connection name") as HTMLInputElement).value).toBe("t80-a3d1-com");
  });

  it("keeps a name the user typed when the device does not change", async () => {
    await open();

    fireEvent.change(screen.getByLabelText("Connection name"), { target: { value: "n60-a1d1-debug" } });
    fireEvent.click(screen.getByText("COM5"));

    expect((screen.getByLabelText("Connection name") as HTMLInputElement).value).toBe("n60-a1d1-debug");
  });

  it("shows the device's tags as plain pills when nothing can change them", async () => {
    await open();

    expect(screen.getByText("ACME")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /remove tag/i })).toBeNull();
    expect(screen.queryByRole("button", { name: "+ Add" })).toBeNull();
  });

  it("removes a tag of the chosen device from the dialog (figure 7)", async () => {
    const onTagsChange = vi.fn().mockResolvedValue(undefined);
    render(<NewSerialDialog catalog={catalog} connections={{}} onSubmit={vi.fn()} onCancel={vi.fn()} onTagsChange={onTagsChange} />);
    await screen.findByText("COM5");

    fireEvent.click(screen.getByRole("button", { name: /remove tag ACME/i }));

    await waitFor(() => expect(onTagsChange).toHaveBeenCalledWith("n60-a1d1", []));
  });

  it("adds a tag to the chosen device through the picker", async () => {
    const onTagsChange = vi.fn().mockResolvedValue(undefined);
    render(<NewSerialDialog catalog={catalog} connections={{}} onSubmit={vi.fn()} onCancel={vi.fn()} onTagsChange={onTagsChange} />);
    await screen.findByText("COM5");

    fireEvent.click(screen.getByRole("button", { name: "+ Add" }));
    fireEvent.click(screen.getByRole("button", { name: "pick globex" }));

    await waitFor(() => expect(onTagsChange).toHaveBeenCalledWith("n60-a1d1", ["acme", "globex"]));
  });

  it("shows why a tag change did not stick and keeps the dialog open", async () => {
    const onTagsChange = vi.fn().mockRejectedValue({ kind: "error", message: "could not save the device", blockedBy: null });
    render(<NewSerialDialog catalog={catalog} connections={{}} onSubmit={vi.fn()} onCancel={vi.fn()} onTagsChange={onTagsChange} />);
    await screen.findByText("COM5");

    fireEvent.click(screen.getByRole("button", { name: /remove tag ACME/i }));

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("did not finish"));
  });

  it("lets a device open another serial connection while one is up, and names it apart", async () => {
    const { onSubmit } = await open(undefined, undefined, {
      "n60-a1d1": [{ name: "n60-a1d1-com", state: "connected" }],
    });

    expect(screen.queryByRole("status")).toBeNull();
    expect((screen.getByLabelText("Connection name") as HTMLInputElement).value).toBe("n60-a1d1-com-2");
    fireEvent.click(screen.getByText("COM5"));
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
  });

  it("refuses a connection name that any open connection has, even one of another device", async () => {
    const { onSubmit } = await open(undefined, undefined, {
      "t80-a3d1": [{ name: "lab-bench", state: "connected" }],
    });

    fireEvent.change(screen.getByLabelText("Connection name"), { target: { value: "lab-bench" } });
    fireEvent.click(screen.getByText("COM5"));
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("alert").textContent).toMatch(/already|taken|in use/i);
  });

  it("reports a name the backend found taken as a name problem, not as a busy device", async () => {
    const onSubmit = vi.fn().mockRejectedValue({ kind: "nameTaken", message: "x", blockedBy: "n60-a1d1-com" });
    await open(onSubmit);

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => expect(screen.getByRole("alert").textContent).toMatch(/already|taken|in use/i));
  });

  it("explains that an adapter without a serial number will not reconnect by itself", async () => {
    await open();

    fireEvent.click(screen.getByText("COM21"));

    expect(screen.getByText(/no serial number/i)).toBeTruthy();
  });

  it("says nothing about reconnecting for an adapter that has a serial number", async () => {
    await open();

    fireEvent.click(screen.getByText("COM5"));

    expect(screen.queryByText(/no serial number/i)).toBeNull();
  });

  it("will not open without a connection name", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.change(screen.getByLabelText("Connection name"), { target: { value: "  " } });
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("alert").textContent).toContain("connection name");
  });

  it.each(["UPPER", "has space", "a_b", "-lead", "trail-", "a--b", "x".repeat(33)])(
    "refuses the connection name %j, which is not a valid ID",
    async (name) => {
      const { onSubmit } = await open();

      fireEvent.click(screen.getByText("COM5"));
      fireEvent.change(screen.getByLabelText("Connection name"), { target: { value: name } });
      fireEvent.click(screen.getByRole("button", { name: "Open" }));

      expect(onSubmit).not.toHaveBeenCalled();
      expect(screen.getByRole("alert")).toBeTruthy();
    },
  );

  it("refuses a connection name the device already uses", async () => {
    const { onSubmit } = await open(undefined, undefined, {
      "n60-a1d1": [{ name: "n60-a1d1-debug", state: "disconnected" }],
    });

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.change(screen.getByLabelText("Connection name"), { target: { value: "n60-a1d1-debug" } });
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("alert").textContent).toContain("already");
  });

  it("submits the chosen view, encoding and timestamp setting", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.change(screen.getByLabelText("Encoding"), { target: { value: "gbk" } });
    fireEvent.click(screen.getByLabelText("Show on every line"));
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0]?.[0].display).toEqual({
      mode: "text",
      charset: "gbk",
      perLineTimestamp: false,
    });
  });

  it("submits hex as the view", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.click(screen.getByRole("button", { name: "HEX" }));
    fireEvent.click(screen.getByRole("button", { name: "Open" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0]?.[0].display.mode).toBe("hex");
  });

  it("turns the encoding choice off while hex is the view", async () => {
    await open();

    fireEvent.click(screen.getByRole("button", { name: "HEX" }));

    expect((screen.getByLabelText("Encoding") as HTMLSelectElement).disabled).toBe(true);
  });

  it("shows the timestamp on every line by default", async () => {
    await open();

    expect((screen.getByLabelText("Show on every line") as HTMLInputElement).checked).toBe(true);
  });
});

describe("NewSerialDialog moves (DESIGN.md 3.1.12)", () => {
  it("moves when its header is held and dragged, and stays put when a field is", async () => {
    await open();
    const header = screen.getByRole("heading", { name: "New serial session" }).parentElement as HTMLElement;
    const card = header.parentElement as HTMLElement;
    window.innerWidth = 1200;
    window.innerHeight = 900;
    card.getBoundingClientRect = () =>
      ({ left: 200, top: 28, right: 980, bottom: 700, width: 780, height: 672 }) as DOMRect;

    fireEvent.mouseDown(header, { button: 0, clientX: 300, clientY: 40 });
    fireEvent.mouseMove(window, { clientX: 360, clientY: 120 });
    fireEvent.mouseUp(window);

    expect(card.style.translate).toBe("60px 80px");
    expect(header.hasAttribute("data-drag-handle")).toBe(true);
  });
});

describe("NewSerialDialog last settings and double-click (F-SER-11)", () => {
  const portPressed = () =>
    ["COM3", "COM5", "COM21"].map((n) => screen.getByText(n).closest("button")?.getAttribute("aria-pressed") === "true");

  const last = {
    port: "COM5",
    baudRate: 921_600,
    dataBits: 7,
    parity: "even",
    stopBits: 2,
    flowControl: "xonXoff",
  };

  it("preselects the port and line parameters the device used last", async () => {
    api.lastSerial.mockResolvedValue(last);
    const { onSubmit } = await open();

    await waitFor(() => expect(screen.getByText("COM5").closest("button")?.getAttribute("aria-pressed")).toBe("true"));
    expect((screen.getByLabelText("Baud rate") as HTMLSelectElement).value).toBe("921600");
    expect((screen.getByLabelText("Data bits") as HTMLSelectElement).value).toBe("7");
    expect((screen.getByLabelText("Parity") as HTMLSelectElement).value).toBe("even");
    expect((screen.getByLabelText("Stop bits") as HTMLSelectElement).value).toBe("2");
    expect(api.lastSerial).toHaveBeenCalledWith("n60-a1d1");

    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.lastCall?.[0]).toMatchObject({
      port: "COM5",
      line: { baudRate: 921_600, dataBits: 7, parity: "even", stopBits: 2, flowControl: "xonXoff" },
    });
  });

  it("shows an unusual baud rate as a custom value", async () => {
    api.lastSerial.mockResolvedValue({ ...last, baudRate: 250_000 });
    await open();

    await waitFor(() => expect((screen.getByLabelText("Baud rate") as HTMLSelectElement).value).toBe("custom"));
    expect((screen.getByLabelText("Custom baud rate") as HTMLInputElement).value).toBe("250000");
  });

  it("keeps the parameters but selects nothing when the last port is not listed", async () => {
    api.lastSerial.mockResolvedValue({ ...last, port: "COM99" });
    await open();

    await waitFor(() => expect((screen.getByLabelText("Baud rate") as HTMLSelectElement).value).toBe("921600"));
    expect(portPressed()).toEqual([false, false, false]);
  });

  it("leaves the defaults when the device has no earlier serial connection", async () => {
    await open();

    expect((screen.getByLabelText("Baud rate") as HTMLSelectElement).value).toBe("115200");
    expect(portPressed()).toEqual([false, false, false]);
  });

  it("loads the settings of the device that is chosen", async () => {
    api.lastSerial.mockImplementation(async (id: string) =>
      id === "t80-a3d1" ? { ...last, port: "COM21", baudRate: 19_200 } : null,
    );
    await open();

    fireEvent.change(screen.getByLabelText("Device"), { target: { value: "t80-a3d1" } });

    await waitFor(() => expect((screen.getByLabelText("Baud rate") as HTMLSelectElement).value).toBe("19200"));
    expect(screen.getByText("COM21").closest("button")?.getAttribute("aria-pressed")).toBe("true");
  });

  it("opens the port at once on a double-click, as selecting it and pressing Open does", async () => {
    const { onSubmit } = await open();

    fireEvent.doubleClick(screen.getByText("COM5"));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.lastCall?.[0]).toMatchObject({ port: "COM5", deviceId: "n60-a1d1" });
  });

  it("shows why the dialog opened by itself", async () => {
    render(
      <NewSerialDialog catalog={catalog} connections={{}} notice="COM9 is gone." onSubmit={vi.fn()} onCancel={vi.fn()} />,
    );
    await screen.findByText("COM5");

    expect(screen.getByText("COM9 is gone.")).toBeTruthy();
  });

  it("gives the same validation message on a double-click and opens nothing", async () => {
    const { onSubmit } = await open();
    fireEvent.change(screen.getByLabelText("Connection name"), { target: { value: "Bad Name" } });

    fireEvent.doubleClick(screen.getByText("COM5"));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("alert").textContent).toMatch(/lowercase/i);
  });
});
