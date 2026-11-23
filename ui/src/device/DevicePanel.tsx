import "./device.css";

import { useEffect, useState } from "react";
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

/**
 * Device management: the list, the new and edit form, and the tag library
 * (mockup figure 8, F-DEV-01, F-DEV-06). A load failure is shown as an error and
 * never as an empty list, because an empty list looks like "no data" and invites
 * the user to create what is already there. `startNew` opens on the new-device
 * form, for Device, New device in the menu.
 */
export function DevicePanel({ startNew = false }: { startNew?: boolean }) {
  const { t } = useTranslation();
  const [catalog, setCatalog] = useState<Catalog | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [mode, setMode] = useState<Mode>(startNew ? { kind: "new" } : { kind: "list" });
  const [tab, setTab] = useState<"devices" | "tags">("devices");
  const [deleting, setDeleting] = useState<DeviceView | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [endpoints, setEndpoints] = useState<EndpointView[]>([]);

  useEffect(() => {
    let alive = true;
    getCatalog()
      .then((value) => {
        if (alive) setCatalog(value);
      })
      .catch((reason: unknown) => {
        if (alive)
          setLoadError(
            reason instanceof Error ? reason.message : String(reason),
          );
      });
    return () => {
      alive = false;
    };
  }, []);

  // The AI egress section of the edit window lists the endpoints. A failure
  // leaves the list empty; the section still shows the other settings.
  const editing = mode.kind === "edit";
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

  if (loadError !== null) {
    return (
      <div role="alert" className="srx-panel__alert">
        {t("device.loadFailed")} {loadError}
      </div>
    );
  }
  if (catalog === null) {
    return <p className="srx-panel__empty">{t("device.loading")}</p>;
  }

  const tagById = new Map(catalog.tags.map((tag) => [tag.id, tag]));

  const save = async (form: DeviceFormData) => {
    let next =
      mode.kind === "edit"
        ? await updateDevice(mode.device.id, form)
        : await createDevice(form);
    if (mode.kind === "edit" && form.ai !== undefined && aiChanged(mode.device, form.ai)) {
      next = await setDeviceAi(mode.device.id, form.ai);
    }
    setCatalog(next);
    setMode({ kind: "list" });
  };

  const confirmDelete = (device: DeviceView) => {
    setError(null);
    deleteDevice(device.id)
      .then(setCatalog)
      .catch((reason: unknown) => {
        setError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => setDeleting(null));
  };

  if (mode.kind !== "list") {
    return (
      <DeviceForm
        catalog={catalog}
        initial={mode.kind === "edit" ? mode.device : undefined}
        endpoints={endpoints}
        onSubmit={save}
        onCancel={() => setMode({ kind: "list" })}
      />
    );
  }

  return (
    <section className="srx-panel">
      <header className="srx-panel__hd">
        <h2>{t("device.panelTitle")}</h2>
        <div role="tablist" className="srx-panel__tabs">
          <button
            type="button"
            role="tab"
            aria-selected={tab === "devices"}
            onClick={() => setTab("devices")}
          >
            {t("device.tabDevices")}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === "tags"}
            onClick={() => setTab("tags")}
          >
            {t("device.tabTags")}
          </button>
        </div>
        {tab === "devices" && (
          <button
            type="button"
            className="srx-panel__primary"
            onClick={() => setMode({ kind: "new" })}
          >
            {t("device.newDevice")}
          </button>
        )}
      </header>
      {error !== null && (
        <div role="alert" className="srx-panel__alert">
          {error}
        </div>
      )}

      {tab === "tags" ? (
        <TagManager catalog={catalog} onChange={setCatalog} />
      ) : catalog.devices.length === 0 ? (
        <p className="srx-panel__empty">{t("device.noDevices")}</p>
      ) : (
        <ul className="srx-panel__list">
          {catalog.devices.map((device) => (
            <li key={device.id} className="srx-panel__row">
              <div className="srx-panel__main">
                <strong>{device.name}</strong>
                {(device.modelNo !== null ||
                  device.softwareVersion !== null) && (
                  <span className="srx-panel__meta">
                    {[device.modelNo, device.softwareVersion]
                      .filter((v) => v !== null)
                      .join(" · ")}
                  </span>
                )}
              </div>
              <TagPillRow
                tags={device.tags.flatMap((id) => {
                  const tag = tagById.get(id);
                  return tag === undefined ? [] : [tag];
                })}
              />
              <div className="srx-panel__actions">
                <button
                  type="button"
                  className="srx-panel__icon"
                  aria-label={t("device.editDevice", { name: device.name })}
                  onClick={() => setMode({ kind: "edit", device })}
                >
                  <Icon name="edit" />
                </button>
                <button
                  type="button"
                  className="srx-panel__icon"
                  aria-label={t("device.deleteDevice", { name: device.name })}
                  onClick={() => setDeleting(device)}
                >
                  <Icon name="trash" />
                </button>
              </div>
            </li>
          ))}
        </ul>
      )}

      {deleting !== null && (
        <div className="srx-dialog-backdrop">
          <DraggableCard
            role="alertdialog"
            aria-modal="true"
            className="srx-panel__confirm"
          >
            <p>{t("device.deleteQuestion", { name: deleting.name })}</p>
            <div className="srx-panel__confirm-actions">
              <button type="button" onClick={() => setDeleting(null)}>
                {t("device.cancel")}
              </button>
              <button
                type="button"
                className="srx-panel__danger"
                onClick={() => confirmDelete(deleting)}
              >
                {t("device.confirmDelete")}
              </button>
            </div>
          </DraggableCard>
        </div>
      )}
    </section>
  );
}
