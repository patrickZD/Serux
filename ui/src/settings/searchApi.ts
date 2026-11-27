// Search service commands (T92, DESIGN.md 4.10.4). Types mirror
// `src-tauri/src/search_commands.rs`.
//
// The key goes to the backend once, inside `search_save`, and is stored by the
// system credential store. No type here can carry it back: a view says only
// whether a key is saved (RL-03, RL-15).
import { invoke } from "@tauri-apps/api/core";

import type { KeyChange } from "./endpointsApi";

export type SearchKind = "searxng" | "deepseek" | "brave";

export interface ProviderView {
  id: string;
  name: string;
  kind: SearchKind;
  /** `searxng` only; the other kinds have a fixed address. */
  baseUrl: string | null;
  /** A key is saved. The key itself never comes back. */
  hasKey: boolean;
  enabled: boolean;
}

export interface SearchList {
  providers: ProviderView[];
  /** Domains `web_fetch` may read without asking. */
  allowedDomains: string[];
  /** `host:port` of private addresses the person listed. */
  allowPrivateHosts: string[];
  /** `http://host:port` the web tools go through; `null` means direct. */
  proxy: string | null;
  /** Why `search.toml` was not used, when it was not. */
  problem: string | null;
}

export interface ProviderInput {
  /** `null` for a new service; the backend makes the id from the name. */
  id: string | null;
  name: string;
  kind: SearchKind;
  baseUrl: string | null;
  enabled: boolean;
  key: KeyChange;
}

/** How a connection test went. Never what came back. */
export type TestStatus = "ok" | "notAllowed" | "auth" | "rateLimited" | "timeout" | "unreachable";

export interface TestResult {
  status: TestStatus;
  ms: number;
}

export const searchList = (): Promise<SearchList> => invoke<SearchList>("search_list");

export const searchSave = (input: ProviderInput): Promise<ProviderView> =>
  invoke<ProviderView>("search_save", { input });

export const searchDelete = (id: string): Promise<void> => invoke<void>("search_delete", { id });

export const searchSetEnabled = (id: string, enabled: boolean): Promise<ProviderView> =>
  invoke<ProviderView>("search_set_enabled", { id, enabled });

export const searchSetDomains = (domains: string[]): Promise<string[]> =>
  invoke<string[]>("search_set_domains", { domains });

export const searchSetPrivateHosts = (hosts: string[]): Promise<string[]> =>
  invoke<string[]>("search_set_private_hosts", { hosts });

export const searchSetProxy = (proxy: string): Promise<string | null> =>
  invoke<string | null>("search_set_proxy", { proxy });

export const searchTest =(id: string): Promise<TestResult> => invoke<TestResult>("search_test", { id });

/** What the settings section calls. Injected, so tests need no Tauri. */
export interface SearchApi {
  list: () => Promise<SearchList>;
  save: (input: ProviderInput) => Promise<ProviderView>;
  remove: (id: string) => Promise<void>;
  setEnabled: (id: string, enabled: boolean) => Promise<ProviderView>;
  setDomains: (domains: string[]) => Promise<string[]>;
  setPrivateHosts: (hosts: string[]) => Promise<string[]>;
  /** An empty text clears the proxy. Resolves to the saved value. */
  setProxy: (proxy: string) => Promise<string | null>;
  test: (id: string) => Promise<TestResult>;
}

export const liveSearchApi: SearchApi = {
  list: searchList,
  save: searchSave,
  remove: searchDelete,
  setEnabled: searchSetEnabled,
  setDomains: searchSetDomains,
  setPrivateHosts: searchSetPrivateHosts,
  setProxy: searchSetProxy,
  test: searchTest,
};
