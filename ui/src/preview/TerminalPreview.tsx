import { useEffect, useState } from "react";

import { TerminalPanel, type AttachConnection } from "../terminal/TerminalPanel";
import { bannerFor } from "../terminal/banner";
import { applyTheme, type ResolvedTheme } from "../theme/useTheme";
import htopUrl from "../../../tests/fixtures/transcripts/htop_one_screen.bin?url";

// Development preview of the terminal (T-fix 2026-11-21). The real TerminalPanel
// is fed fixed bytes through `attach`, so font, row height, cursor, scrollbars,
// selection and the time column can be looked at in a browser with no Tauri
// backend. Removed from release bundles: main.tsx only imports it in DEV.
//
// `#terminal` shows a shell session; `#terminal-vim` adds a full-screen vim
// screen; `#terminal-light` switches to the light theme.

const ENC = new TextEncoder();

async function htopBytes(): Promise<Uint8Array> {
  // The fixture is outside ui/, Vite's root, so it is served through `?url`.
  const res = await fetch(htopUrl);
  const all = new Uint8Array(await res.arrayBuffer());
  // The recording ends with htop quitting (ESC[24d ESC[J ... ESC[?1049l). Stop
  // before that, so the htop screen stays to be looked at.
  const quit = new TextDecoder("latin1").decode(all).lastIndexOf("\u001b[24d\u001b[J");
  return quit < 0 ? all : all.slice(0, quit);
}

const LS = [
  "user@ms-1826:~$ ls",
  "99-realsense-libusb-custom.rules   Public",
  "cantest                            rustdesk-1.4.1-aarch64.deb",
  "data                               setup_1826.sh",
  "Desktop                            snap",
  "Documents                          snapd_24724.assert",
  "Downloads                          snapd_24724.snap",
  "hotplug-realsense.sh               Templates",
  "jetson-jtop-patch                  test-guanjie-only4.py",
  "jetson-jtop-patch.tgz              tmp",
  "matrixMulCUBLAS                    todesk-v4.7.2.0-arm64.deb",
  "Music                              Videos",
  "nvme-boot                          wifi_fix.sh",
  "'nxpower(1).sh'                    wifi_fix.zip",
  "Pictures",
  "user@ms-1826:~$ 中文宽字符 测试",
];

const VIM = [
  "\u001b[?1049h\u001b[H\u001b[2J",
  "zhangdong\r\n",
  ...Array.from({ length: 20 }, () => "\u001b[34m~\u001b[0m\r\n"),
  "\u001b[24;1H\"main.c\" 1L, 10B",
  "\u001b[1;10H",
].join("");

function makeAttach(withVim: boolean): AttachConnection {
  return async (_id, sink) => {
    const at = Date.now();
    // One burst, as a device answers `ls`: every line arrives in the same batch.
    window.setTimeout(() => sink(ENC.encode(`${LS.join("\r\n")}\r\n`), at), 50);
    if (withVim) {
      window.setTimeout(() => sink(ENC.encode(VIM), Date.now()), 600);
    }
    if (window.location.hash.includes("htop")) {
      window.setTimeout(() => void htopBytes().then((b) => sink(b, Date.now())), 600);
    }
    return {
      connection: {
        input: async (bytes: Uint8Array) => {
          // Echo what is typed, as a device does.
          sink(bytes, Date.now());
        },
        paste: async () => false,
        resize: async () => {},
        setView: async () => {},
        close: async () => {},
      },
      truncated: false,
    };
  };
}

export function TerminalPreview() {
  const hash = window.location.hash;
  const [theme] = useState<ResolvedTheme>(hash.includes("light") ? "light" : "dark");
  useEffect(() => applyTheme(theme), [theme]);
  return (
    <div style={{ height: "100vh", display: "flex", flexDirection: "column" }}>
      <div style={{ flex: 1, minHeight: 0 }}>
        <TerminalPanel
          connectionId="com:preview"
          attach={makeAttach(hash.includes("vim"))}
          banner={bannerFor({
            kind: "serial",
            version: "0.1.0",
            port: "COM9",
            baud: 115200,
            dataBits: 8,
            parity: "none",
            stopBits: 1,
          })}
        />
      </div>
    </div>
  );
}
