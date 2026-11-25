import "./device.css";

import { useEffect, useId, useRef, useState, type HTMLAttributes } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";

import { endpointList, type EndpointView } from "../settings/endpointsApi";
import { TagManager } from "../tags/TagManager";
import { Icon } from "../theme/Icon";
import { DraggableCard } from "../theme/DraggableCard";
import { TagPillRow } from "../tags/TagPill";
import {
  createDevice,
  deleteDevice,
  getCatalog,
  setDeviceAi,
  updateDevice,
  type AiSettingsForm,
  type Catalog,
  type DeviceForm as DeviceFormData,
  type DeviceView,
} from "./api";
import { DeviceForm } from "./DeviceForm";

/** True when the AI settings in the form differ from what the device has. */
function aiChanged(device: DeviceView, ai: AiSettingsForm): boolean {
  return (
    ai.endpoint !== (device.endpoint ?? null) ||
    JSON.stringify(ai.redactionOff) !== JSON.stringify(device.redactionOff ?? []) ||
    JSON.stringify(ai.customTerms) !== JSON.stringify(device.customTerms ?? [])
  );
}

type Mode =
  { kind: "list" } | { kind: "new" } | { kind: "edit"; device: DeviceView };

type Tab = "devices" | "tags";

function messageOf(reason: unknown): string {
  return reason instanceof Error ? reason.message : String(reason);
}

/**
 * Escape for the page: calls `run` (cancel the delete question, or close the
 * page) unless something inside already used the key.
 */
function escapeKey(run: (() => void) | undefined) {
  return (e: React.KeyboardEvent) => {
    // The device form is portaled out of the page; its keys bubble here through React only.
    if (!e.currentTarget.contains(e.target as Node)) {
      return;
    }
    if (e.key === "Escape" && !e.defaultPrevented && run !== undefined) {
      e.preventDefault();
      run();
    }
  };
}

/**
 * Focus `page` each time it becomes shown (on open, and when the device form
 * closes), so Escape reaches it without a click first.
 */
function useFocusWhenShown(page: React.RefObject<HTMLElement | null>, shown: boolean) {
  useEffect(() => {
    if (shown) page.current?.focus();
  }, [page, shown]);
}

/** Saving the form and deleting a device. Each answer replaces the catalog. */
function useDeviceActions(mode: Mode, setMode: (mode: Mode) => void, setCatalog: (next: Catalog) => void) {
  const [deleting, setDeleting] = useState<DeviceView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const save = async (form: DeviceFormData) => {
    const editing = mode.kind === "edit" ? mode.device : null;
    let next = editing !== null ? await updateDevice(editing.id, form) : await createDevice(form);
    if (editing !== null && form.ai !== undefined && aiChanged(editing, form.ai)) {
      next = await setDeviceAi(editing.id, form.ai);
    }
    setCatalog(next);
    setMode({ kind: "list" });
  };
  const confirmDelete = (device: DeviceView) => {
    setError(null);
    deleteDevice(device.id)
      .then(setCatalog)
      .catch((reason: unknown) => setError(messageOf(reason)))
      .finally(() => setDeleting(null));
  };
  return { deleting, setDeleting, error, save, confirmDelete };
}

/** The catalog, read once. A failure is kept as its message, never as an empty list. */
function useCatalog() {
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    getCatalog()
      .then((value) => {
        if (alive) setCatalog(value);
      })
      .catch((reason: unknown) => {
        if (alive) setLoadError(messageOf(reason));
      });
    return () => {
      alive = false;
    };
  }, []);
  return { catalog, setCatalog, loadError };
}

/**
 * The endpoints the edit window's AI egress section lists. A failure leaves
 * the list empty; the section still offers the default.
 */
function useEndpoints(editing: boolean): EndpointView[] {
  const [endpoints, setEndpoints] = useState<EndpointView[]>([]);
  useEffect(() => {
    if (!editing) {
      return;
    }
    let alive = true;
    endpointList()
      .then((value) => {
        if (alive) setEndpoints(value.endpoints);
      })
      .catch(() => {
        if (alive) setEndpoints([]);
      });
    return () => {
      alive = false;
    };
  }, [editing]);
  return endpoints;
}

/**
 * The page's one header row (DESIGN.md 3.7, 2026-11-24): the title, the
 * devices / tags switch, New device, and the close button at the right end,
 * as in the conversation history header (DESIGN.md 4.9.13).
 */
function PanelHead(props: {
  titleId: string;
  tab: Tab;
  onTab: (tab: Tab) => void;
  onNew?: () => void;
  onClose?: () => void;
  handleProps?: HTMLAttributes<HTMLElement>;
}) {
  const { t } = useTranslation();
  const tabButton = (tab: Tab, label: string) => (
    <button type="button" role="tab" aria-selected={props.tab === tab} onClick={() => props.onTab(tab)}>
      {label}
    </button>
  );
  return (
    <header className="srx-panel__hd" {...props.handleProps}>
      <h2 id={props.titleId}>{t("device.panelTitle")}</h2>
      <div role="tablist" className="srx-panel__tabs">
        {tabButton("devices", t("device.tabDevices"))}
        {tabButton("tags", t("device.tabTags"))}
      </div>
      <div className="srx-panel__end">
        {props.onNew !== undefined && (
          <button type="button" className="srx-panel__primary" onClick={props.onNew}>
            {t("device.newDevice")}
          </button>
        )}
        {props.onClose !== undefined && (
          <button
            type="button"
            className="srx-panel__icon"
            title={t("app.close")}
            aria-label={t("app.close")}
            onClick={props.onClose}
          >
            <Icon name="close" size={14} />
          </button>
        )}
      </div>
    </header>
  );
}

/** One row per device: name, model and version, tags, edit and delete. */
function DeviceList(props: {
  catalog: Catalog;
  onEdit: (device: DeviceView) => void;
  onDelete: (device: DeviceView) => void;
}) {
  const { t } = useTranslation();
  const tagById = new Map(props.catalog.tags.map((tag) => [tag.id, tag]));
  return (
    <ul className="srx-panel__list">
      {props.catalog.devices.map((device) => (
        <li key={device.id} className="srx-panel__row">
          <div className="srx-panel__main">
            <strong>{device.name}</strong>
            {(device.modelNo !== null || device.softwareVersion !== null) && (
              <span className="srx-panel__meta">
                {[device.modelNo, device.softwareVersion].filter((v) => v !== null).join(" · ")}
              </span>
            )}
          </div>
          <TagPillRow tags={device.tags.flatMap((id) => tagById.get(id) ?? [])} />
          <div className="srx-panel__actions">
            <button
              type="button"
              className="srx-panel__icon"
              aria-label={t("device.editDevice", { name: device.name })}
              onClick={() => props.onEdit(device)}
            >
              <Icon name="edit" />
            </button>
            <button
              type="button"
              className="srx-panel__icon"
              aria-label={t("device.deleteDevice", { name: device.name })}
              onClick={() => props.onDelete(device)}
            >
              <Icon name="trash" />
            </button>
          </div>
        </li>
      ))}
    </ul>
  );
}

/** Asks before a device is deleted. Escape cancels it (handled by the page). */
function DeleteQuestion({ device, act }: { device: DeviceView; act: ReturnType<typeof useDeviceActions> }) {
  const { t } = useTranslation();
  return (
    <div className="srx-dialog-backdrop">
      <DraggableCard role="alertdialog" aria-modal="true" className="srx-panel__confirm">
        <p>{t("device.deleteQuestion", { name: device.name })}</p>
        <div className="srx-panel__confirm-actions">
          <button type="button" onClick={() => act.setDeleting(null)}>
            {t("device.cancel")}
          </button>
          <button type="button" className="srx-panel__danger" onClick={() => act.confirmDelete(device)}>
            {t("device.confirmDelete")}
          </button>
        </div>
      </DraggableCard>
    </div>
  );
}

/** What is under the header: the load state, then the device list or the tag library. */
function PanelBody(props: {
  catalog: Catalog | null;
  loadError: string | null;
  error: string | null;
  tab: Tab;
  onCatalog: (next: Catalog) => void;
  onEdit: (device: DeviceView) => void;
  onDelete: (device: DeviceView) => void;
}) {
  const { t } = useTranslation();
  const { catalog } = props;
  if (props.loadError !== null) {
    return (
      <div role="alert" className="srx-panel__alert">
        {t("device.loadFailed")} {props.loadError}
      </div>
    );
  }
  if (catalog === null) {
    return <p className="srx-panel__empty">{t("device.loading")}</p>;
  }
  return (
    <>
      {props.error !== null && (
        <div role="alert" className="srx-panel__alert">
          {props.error}
        </div>
      )}
      {props.tab === "tags" ? (
        <TagManager catalog={catalog} onChange={props.onCatalog} />
      ) : catalog.devices.length === 0 ? (
        <p className="srx-panel__empty">{t("device.noDevices")}</p>
      ) : (
        <DeviceList catalog={catalog} onEdit={props.onEdit} onDelete={props.onDelete} />
      )}
    </>
  );
}

/**
 * Device management: the list, the new and edit form, and the tag library
 * (mockup figure 8, F-DEV-01, F-DEV-06). A load failure is shown as an error and
 * never as an empty list, because an empty list looks like "no data" and invites
 * the user to create what is already there. `startNew` opens on the new-device
 * form, for Device, New device in the menu.
 *
 * Escape closes the page unless something inside used it; with the delete
 * question open it only cancels the question (DESIGN.md 3.7, 2026-11-24). The
 * page takes the focus when it shows, so Escape works without a click first.
 */
export function DevicePanel({
  startNew = false,
  onClose,
  handleProps,
}: {
  startNew?: boolean;
  onClose?: () => void;
  /** Spread on the header when the panel sits in a window that is moved by it (AC-183). */
  handleProps?: HTMLAttributes<HTMLElement>;
}) {
  const titleId = useId();
  const { catalog, setCatalog, loadError } = useCatalog();
  const [mode, setMode] = useState<Mode>(startNew ? { kind: "new" } : { kind: "list" });
  const [tab, setTab] = useState<Tab>("devices");
  const act = useDeviceActions(mode, setMode, setCatalog);
  const endpoints = useEndpoints(mode.kind === "edit");
  const page = useRef<HTMLElement>(null);
  useFocusWhenShown(page, mode.kind === "list" || catalog === null);
  const { deleting } = act;

  const form =
    mode.kind !== "list" && catalog !== null
      ? createPortal(
          <DeviceForm
            catalog={catalog}
            initial={mode.kind === "edit" ? mode.device : undefined}
            endpoints={endpoints}
            onSubmit={act.save}
            onCancel={() => setMode({ kind: "list" })}
          />,
          document.body,
        )
      : null;
  return (
    <section
      className="srx-panel"
      ref={page}
      tabIndex={-1}
      aria-labelledby={titleId}
      onKeyDown={escapeKey(deleting === null ? onClose : () => act.setDeleting(null))}
    >
      <PanelHead
        titleId={titleId}
        tab={tab}
        onTab={setTab}
        onNew={catalog !== null && tab === "devices" ? () => setMode({ kind: "new" }) : undefined}
        onClose={onClose}
        handleProps={handleProps}
      />
      <PanelBody
        catalog={catalog}
        loadError={loadError}
        error={act.error}
        tab={tab}
        onCatalog={setCatalog}
        onEdit={(device) => setMode({ kind: "edit", device })}
        onDelete={act.setDeleting}
      />
      {deleting !== null && <DeleteQuestion device={deleting} act={act} />}
      {form}
    </section>
  );
}
