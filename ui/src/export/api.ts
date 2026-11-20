// Export commands (T41, DESIGN.md 4.14.6). Types mirror
// `src-tauri/src/export_commands.rs`. The window sends a session folder name and a
// connection id, never a path: the place a file goes is chosen in a system dialog
// opened by the backend.
import { invoke } from "@tauri-apps/api/core";

export interface ExportConnection {
  id: string;
  kind: "serial" | "ssh";
  displayName: string;
  /** The name the save dialog starts with. */
  defaultFileName: string;
}

export interface ExportSession {
  sessionName: string;
  deviceId: string;
  deviceName: string;
  /** RFC 3339. */
  startedAt: string;
  /** Still being recorded, so an export is of what is there now. */
  inUse: boolean;
  connections: ExportConnection[];
}

export interface LogExported {
  fileName: string;
  lines: number;
  droppedPartialTail: boolean;
}

export interface DirExported {
  folderName: string;
  files: number;
  bytes: number;
}

export interface ExportApi {
  list: () => Promise<ExportSession[]>;
  /** `null` when the person closed the save dialog. */
  textLog: (session: string, connection: string, fileName: string) => Promise<LogExported | null>;
  /** `null` when the person closed the folder dialog. */
  sessionDir: (session: string) => Promise<DirExported | null>;
}

export const exportApi: ExportApi = {
  list: () => invoke<ExportSession[]>("export_list"),
  textLog: (session, connection, fileName) =>
    invoke<LogExported | null>("export_text_log", { session, connection, fileName }),
  sessionDir: (session) => invoke<DirExported | null>("export_session_dir", { session }),
};
