import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { initI18n } from "../i18n";
import { NewSerialDialog } from "./NewSerialDialog";
import type { Catalog } from "../device/api";
import type { PortView } from "./api";
import type { SavedConnection } from "./rules";

const { api } = vi.hoisted(() => ({ api: { listPorts: vi.fn() } }));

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
  tags: [{ id: "acme", name: "ACME", color: "violet", devicesUsing: 1 }],
  modelSuggestions: [],
  softwareVersionSuggestions: [],
};

beforeEach(async () => {
  localStorage.clear();
  localStorage.setItem("serux.language", "en");
  await initI18n({ navigatorLanguages: ["en-US"] });
  api.listPorts.mockReset();
  api.listPorts.mockResolvedValue(ports);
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

    expect((screen.getByLabelText("Baud rate (bps)") as HTMLSelectElement).value).toBe("115200");
    expect((screen.getByLabelText("Data bits") as HTMLSelectElement).value).toBe("8");
    expect((screen.getByLabelText("Parity") as HTMLSelectElement).value).toBe("none");
    expect((screen.getByLabelText("Stop bits") as HTMLSelectElement).value).toBe("1");
    expect((screen.getByLabelText("Flow control") as HTMLSelectElement).value).toBe("none");
    expect((screen.getByLabelText(/DTR/) as HTMLInputElement).checked).toBe(false);
    expect((screen.getByLabelText(/RTS/) as HTMLInputElement).checked).toBe(false);
  });

  it("will not open without a chosen port", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("alert").textContent).toContain("Choose a port");
  });

  it("sends the chosen port and the line parameters", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.change(screen.getByLabelText("Baud rate (bps)"), { target: { value: "9600" } });
    fireEvent.change(screen.getByLabelText("Parity"), { target: { value: "even" } });
    fireEvent.click(screen.getByLabelText(/DTR/));
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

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
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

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
    fireEvent.change(screen.getByLabelText("Baud rate (bps)"), { target: { value: "custom" } });
    fireEvent.change(screen.getByLabelText("Custom baud rate"), { target: { value: "74880" } });
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
    expect(onSubmit.mock.calls[0]?.[0].line.baudRate).toBe(74880);
  });

  it.each(["", "abc", "49", "4000001", "9600.5", "-9600"])(
    "refuses the custom baud rate %j",
    async (text) => {
      const { onSubmit } = await open();

      fireEvent.click(screen.getByText("COM5"));
      fireEvent.change(screen.getByLabelText("Baud rate (bps)"), { target: { value: "custom" } });
      fireEvent.change(screen.getByLabelText("Custom baud rate"), { target: { value: text } });
      fireEvent.click(screen.getByRole("button", { name: "Open port" }));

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

  it("shows the backend's refusal and stays open", async () => {
    const onSubmit = vi.fn().mockRejectedValue(new Error("the port is in use by another program"));
    await open(onSubmit);

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

    await waitFor(() =>
      expect(screen.getByRole("alert").textContent).toContain("in use by another program"),
    );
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

  it("shows the device's tags without letting them be edited here", async () => {
    await open();

    expect(screen.getByText("ACME")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /remove tag/i })).toBeNull();
  });

  it("warns as soon as the device is chosen, names the connection in the way and disables Open", async () => {
    const { onSubmit } = await open(undefined, undefined, {
      "n60-a1d1": [{ name: "n60-a1d1-com", state: "connected" }],
    });

    // No port picked and nothing clicked: the notice is already there.
    const notice = screen.getByRole("status");
    expect(notice.textContent).toContain("n60-a1d1-com");
    expect(notice.textContent).toContain("Disconnect");
    expect(notice.textContent).toContain("will not");
    const open_ = screen.getByRole("button", { name: "Open port" }) as HTMLButtonElement;
    expect(open_.disabled).toBe(true);
    fireEvent.click(screen.getByText("COM5"));
    fireEvent.click(open_);
    expect(onSubmit).not.toHaveBeenCalled();
  });

  it("drops the notice and enables Open when another device is chosen", async () => {
    await open(undefined, undefined, {
      "n60-a1d1": [{ name: "n60-a1d1-com", state: "connected" }],
    });

    fireEvent.change(screen.getByLabelText("Device"), { target: { value: "t80-a3d1" } });

    expect(screen.queryByRole("status")).toBeNull();
    const open_ = screen.getByRole("button", { name: "Open port" }) as HTMLButtonElement;
    expect(open_.disabled).toBe(false);
  });

  it("shows no notice for a device whose serial connection is down", async () => {
    await open(undefined, undefined, {
      "n60-a1d1": [{ name: "n60-a1d1-com", state: "disconnected" }],
    });

    expect(screen.queryByRole("status")).toBeNull();
  });

  it("offers to disconnect the connection in the way, and does nothing else", async () => {
    const onDisconnect = vi.fn().mockResolvedValue(undefined);
    render(
      <NewSerialDialog
        catalog={catalog}
        connections={{ "n60-a1d1": [{ name: "n60-a1d1-com", state: "connected" }] }}
        onSubmit={vi.fn()}
        onCancel={vi.fn()}
        onDisconnect={onDisconnect}
      />,
    );
    await screen.findByText("COM5");

    fireEvent.click(screen.getByRole("button", { name: /disconnect n60-a1d1-com/i }));

    await waitFor(() => expect(onDisconnect).toHaveBeenCalledWith("n60-a1d1", "n60-a1d1-com"));
  });

  it("allows another device to open while this one is busy", async () => {
    const { onSubmit } = await open(undefined, undefined, {
      "n60-a1d1": [{ name: "n60-a1d1-com", state: "connected" }],
    });

    fireEvent.change(screen.getByLabelText("Device"), { target: { value: "t80-a3d1" } });
    fireEvent.click(screen.getByText("COM5"));
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

    await waitFor(() => expect(onSubmit).toHaveBeenCalledTimes(1));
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
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("alert").textContent).toContain("connection name");
  });

  it.each(["UPPER", "has space", "a_b", "-lead", "trail-", "a--b", "x".repeat(33)])(
    "refuses the connection name %j, which is not a valid ID",
    async (name) => {
      const { onSubmit } = await open();

      fireEvent.click(screen.getByText("COM5"));
      fireEvent.change(screen.getByLabelText("Connection name"), { target: { value: name } });
      fireEvent.click(screen.getByRole("button", { name: "Open port" }));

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
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("alert").textContent).toContain("already");
  });

  it("submits the chosen view, encoding and timestamp setting", async () => {
    const { onSubmit } = await open();

    fireEvent.click(screen.getByText("COM5"));
    fireEvent.change(screen.getByLabelText("Encoding"), { target: { value: "gbk" } });
    fireEvent.click(screen.getByLabelText("Show on every line"));
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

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
    fireEvent.click(screen.getByRole("button", { name: "Open port" }));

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
