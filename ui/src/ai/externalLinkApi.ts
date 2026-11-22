import { invoke } from "@tauri-apps/api/core";

/**
 * Ask the app to open a link in the system browser (DESIGN.md 4.9.15). The
 * window holds no opener permission; this command checks the URL again in Rust.
 */
export function openExternalUrl(url: string): Promise<void> {
  return invoke<void>("open_external_url", { url });
}
