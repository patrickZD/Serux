// Device and tag commands (T21, T22). Types mirror the camelCase shapes in
// `src-tauri/src/catalog.rs`.
import { invoke } from "@tauri-apps/api/core";

/** A tag colour: a hue in degrees, 0 to 359 (ADR-0054). */
export type TagColor = number;

export interface DeviceView {
  id: string;
  name: string;
  modelNo: string | null;
  /** Board revision such as A1.0 (T190). Missing means not set. */
  hardwareVersion?: string | null;
  softwareVersion: string | null;
  tags: string[];
  // The backend always sends the three AI fields (F-DEV-07). They are optional
  // here so code that only lists devices need not know about them.
  /** Chosen model endpoint; `null` or missing means the global default. */
  endpoint?: string | null;
  /** Redaction categories switched off for this device. */
  redactionOff?: string[];
  customTerms?: string[];
}

export interface TagView {
  id: string;
  name: string;
  color: TagColor;
  devicesUsing: number;
  /** Words that must not leave this computer for devices with this tag (sent by the backend). */
  customTerms?: string[];
}

export interface Catalog {
  devices: DeviceView[];
  tags: TagView[];
  modelSuggestions: string[];
  hardwareVersionSuggestions?: string[];
  softwareVersionSuggestions: string[];
}

export interface TagSearch {
  tags: TagView[];
  offerCreate: boolean;
}

export interface DeviceForm {
  name: string;
  modelNo?: string | null;
  hardwareVersion?: string | null;
  softwareVersion?: string | null;
  tags?: string[];
  /** AI settings, sent only when editing an existing device (F-DEV-07). */
  ai?: AiSettingsForm;
}

export interface AiSettingsForm {
  endpoint: string | null;
  redactionOff: string[];
  customTerms: string[];
}

/** The backend rejects with `{ message }`. Turn any rejection into an Error. */
function asError(reason: unknown): Error {
  if (reason instanceof Error) {
    return reason;
  }
  if (typeof reason === "object" && reason !== null && "message" in reason) {
    return new Error(String((reason as { message: unknown }).message));
  }
  return new Error(String(reason));
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (reason) {
    throw asError(reason);
  }
}

/** Optional fields are sent as null so the backend sees them as "left empty". */
function wire(form: DeviceForm): Record<string, unknown> {
  return {
    name: form.name,
    modelNo: form.modelNo ?? null,
    hardwareVersion: form.hardwareVersion ?? null,
    softwareVersion: form.softwareVersion ?? null,
    tags: form.tags ?? [],
  };
}

export function getCatalog(): Promise<Catalog> {
  return call<Catalog>("catalog_get");
}

export function createDevice(form: DeviceForm): Promise<Catalog> {
  return call<Catalog>("device_create", { form: wire(form) });
}

export function updateDevice(id: string, form: DeviceForm): Promise<Catalog> {
  return call<Catalog>("device_update", { id, form: wire(form) });
}

export function deleteDevice(id: string): Promise<Catalog> {
  return call<Catalog>("device_delete", { id });
}

export function createTag(name: string, color?: TagColor): Promise<Catalog> {
  return call<Catalog>("tag_create", { name, color: color ?? null });
}

export function renameTag(id: string, name: string): Promise<Catalog> {
  return call<Catalog>("tag_rename", { id, name });
}

export function setTagColor(id: string, color: TagColor): Promise<Catalog> {
  return call<Catalog>("tag_set_color", { id, color });
}

export function tagDeleteImpact(id: string): Promise<number> {
  return call<number>("tag_delete_impact", { id });
}

export function deleteTag(id: string): Promise<Catalog> {
  return call<Catalog>("tag_delete", { id });
}

export function searchTags(query: string): Promise<TagSearch> {
  return call<TagSearch>("tag_search", { query });
}

/** Save the AI settings of one device. Redaction changes are audited by the backend. */
export function setDeviceAi(id: string, form: AiSettingsForm): Promise<Catalog> {
  return call<Catalog>("device_ai_set", { id, form });
}

/** Replace the custom words of one customer tag. */
/** One saved SSH password as the device window lists it (ADR-0050). Never the password. */
export interface SavedPasswordView {
  user: string;
  host: string;
  port: number;
  /** False when the credential store no longer has it; the entry can still be deleted. */
  stored: boolean;
}

export function listSshPasswords(deviceId: string): Promise<SavedPasswordView[]> {
  return invoke<SavedPasswordView[]>("device_ssh_passwords", { deviceId });
}

export function deleteSshPassword(
  deviceId: string,
  target: { user: string; host: string; port: number },
): Promise<void> {
  return invoke<void>("device_ssh_password_delete", { deviceId, ...target });
}

/** One saved serial login password as the device window lists it (ADR-0051). Never the password. */
export interface SavedLoginView {
  user: string;
  /** False when the credential store no longer has it; the entry can still be deleted. */
  stored: boolean;
}

export function listLoginPasswords(deviceId: string): Promise<SavedLoginView[]> {
  return invoke<SavedLoginView[]>("device_login_passwords", { deviceId });
}

export function deleteLoginPassword(deviceId: string, user: string): Promise<void> {
  return invoke<void>("device_login_password_delete", { deviceId, user });
}

export function setTagTerms(id: string, terms: string[]): Promise<Catalog> {
  return call<Catalog>("tag_terms_set", { id, terms });
}
