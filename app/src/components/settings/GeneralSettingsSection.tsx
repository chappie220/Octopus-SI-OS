import { settingsTargetProps } from "./settingsCatalog";
import { useEffect, useMemo, useState } from "react";
import { useClientPreferences, useSetClientPreferences, type ClientLanguage, type SendShortcut } from "../../clientPreferences";
import { useClientText } from "../../clientLanguage";
import { OcButton, OcCard, OcGroup, OcSelect, OcSlider, OcSettingsRow, OcStatus, OcSwitch } from "../../design-system/components";
import { type GlyphName } from "../IconGlyphs";
import type { OctopusClientAccessProfile } from "../../electron";
import { useAppErrorToast } from "../../toasts";
import { loadChatSettings, saveChatSettings } from "../chat/storage";
import { providerDefaultModel, providerDefaultReasoningEffort } from "../chat/chatWorkspaceCapabilities";
import type { ClientSurfaceDescriptor } from "../../shell/surfaceTypes";
import { clientNavigationDestinations } from "../../shell/navigation";
import { SettingsHeading } from "./SettingsHeading";
import { MarkActivitySettingsRow, NotificationSoundSettingsRow } from "./NotificationSettingsSection";

import { ProviderSummary, useDeclaredProviders } from "./SettingsProviderState";
import { readProjection, saveSetupFile } from "../../projectionClient";
import { serializeSetupFile, setupFileFromHome, setupFileName } from "../../onboarding/setupFile";
import { useClientExtensions } from "../../extensions/useClientExtensions";
import { HomeModelSetting } from "./HomeModelSetting";

export function GeneralSection({ accessProfile, surfaces }: { accessProfile: OctopusClientAccessProfile; surfaces: ClientSurfaceDescriptor[] }) {
  const t = useClientText();
  const preferences = useClientPreferences();
  const setClientPreferences = useSetClientPreferences();
  const providerState = useDeclaredProviders();
  const [providerInterfaceId, setProviderInterfaceId] = useState(
    () => loadChatSettings(accessProfile).providerInterfaceId,
  );
  const [loginItem, setLoginItem] = useState<{ supported: boolean; enabled: boolean; loading: boolean; error: string }>({
    supported: false,
    enabled: false,
    loading: accessProfile === "live",
    error: "",
  });
  const storedProviderMissing = Boolean(
    !providerState.loading && !providerState.error && providerInterfaceId
      && !providerState.providers.some((provider) => provider.id === providerInterfaceId),
  );
  const extensions = useClientExtensions(accessProfile);
  const [setupExport, setSetupExport] = useState<{ busy: boolean; note: string; error: string }>({ busy: false, note: "", error: "" });
  useAppErrorToast(providerState.error || loginItem.error || setupExport.error);

  async function exportHomeSetup() {
    setSetupExport({ busy: true, note: "", error: "" });
    try {
      const [scope, localPackages, applications, drivers] = await Promise.all([
        readProjection("projection.operator.os.scope"),
        readProjection("projection.operator.os.local_packages"),
        readProjection("projection.operator.os.applications"),
        readProjection("projection.operator.os.drivers"),
      ]);
      const file = setupFileFromHome({
        scope,
        localPackages,
        applications,
        drivers,
        installedExtensionIds: new Set(extensions.extensions.filter((extension) => extension.installed).map((extension) => extension.manifest.id)),
      });
      const saved = await saveSetupFile({ text: serializeSetupFile(file), suggestedName: setupFileName(file) });
      setSetupExport({ busy: false, note: saved.saved ? `Saved ${saved.name}.` : "", error: "" });
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      setSetupExport({ busy: false, note: "", error: message.replace(/^Error invoking remote method '[^']+': (?:Error: )?/, "") || "Octopus could not export this setup." });
    }
  }

  useEffect(() => {
    if (accessProfile !== "live" || !window.octopusTransport?.loginItemSettings) return;
    let cancelled = false;
    window.octopusTransport.loginItemSettings()
      .then((state) => {
        if (!cancelled) setLoginItem({ ...state, loading: false, error: "" });
      })
      .catch((error) => {
        if (!cancelled) setLoginItem({ supported: false, enabled: false, loading: false, error: error instanceof Error ? error.message : String(error) });
      });
    return () => { cancelled = true; };
  }, [accessProfile]);

  async function setOpenAtLogin(enabled: boolean) {
    const bridge = window.octopusTransport;
    if (!bridge?.loginItemSettings) return;
    setLoginItem((current) => ({ ...current, loading: true, error: "" }));
    try {
      const state = await bridge.loginItemSettings({ enabled });
      setLoginItem({ ...state, loading: false, error: "" });
    } catch (error) {
      setLoginItem((current) => ({ ...current, loading: false, error: error instanceof Error ? error.message : String(error) }));
    }
  }
  const providerOptions = useMemo(() => {
    const options = [
      { value: "", label: t("Inherit from Home") },
      ...providerState.providers.map((provider) => ({ value: provider.id, label: provider.label })),
    ];
    if (storedProviderMissing) {
      return [{ value: providerInterfaceId, label: `${providerInterfaceId} · not declared`, disabled: true }, ...options];
    }
    return options;
  }, [providerInterfaceId, providerState.providers, storedProviderMissing, t]);
  const selectedProvider = providerState.providers.find((provider) => provider.id === providerInterfaceId);
  const startupSurfaceOptions = useMemo(() => {
    const options: Array<{ value: string; label: string; glyph: GlyphName; disabled?: boolean }> = clientNavigationDestinations
      .filter((destination) => surfaces.some((surface) => surface.id === destination.surfaceId))
      .map((destination) => ({ value: destination.surfaceId, label: t(destination.label), glyph: destination.glyph }));
    for (const surface of surfaces) {
      if (options.some((option) => option.value === surface.id)) continue;
      options.push({ value: surface.id, label: surface.label, glyph: surface.glyph });
    }
    if (!options.some((option) => option.value === preferences.startupSurfaceId)) {
      options.unshift({ value: preferences.startupSurfaceId, label: `${preferences.startupSurfaceId} · unavailable`, glyph: "descriptor", disabled: true });
    }
    return options;
  }, [preferences.startupSurfaceId, surfaces, t]);

  function selectProvider(next: string) {
    const provider = providerState.providers.find((candidate) => candidate.id === next);
    const model = provider ? providerDefaultModel(provider) : null;
    const reasoningEffort = provider && model
      ? providerDefaultReasoningEffort(provider, model.model)
      : "";
    setProviderInterfaceId(next);
    saveChatSettings({
      providerInterfaceId: next,
      providerModel: model?.model ?? "",
      reasoningEffort,
    }, accessProfile);
  }

  return (
    <section className="settings-section">
      <SettingsHeading
        description={t("Desktop behavior that is stored locally for this client.")}
        title={t("General")}
      />

      <OcGroup title={t("Language")}>
        <OcCard>
          <OcSettingsRow {...settingsTargetProps("general.language")} label={t("Interface language")}
            description={t("Choose the language displayed by this client.")}
            control={<OcSelect<ClientLanguage> label={t("Interface language")} value={preferences.language}
              options={[
                { value: "system", label: t("System default") },
                { value: "en", label: "English" },
                { value: "zh-CN", label: "简体中文" },
              ]}
              onChange={(language) => setClientPreferences({ language })} />} />
        </OcCard>
      </OcGroup>
      {accessProfile === "live" ? <HomeModelSetting providerState={providerState} /> : null}

      <OcGroup title={t("Startup & tasks")} description={t("Choose the launch destination and task display preferences.")}>
        <OcCard>
          <OcSettingsRow {...settingsTargetProps("general.first-surface")}
            control={(
              <OcSelect<string>
                label={t("Open on launch")}
                onChange={(startupSurfaceId) => setClientPreferences({ startupSurfaceId })}
                options={startupSurfaceOptions}
                value={preferences.startupSurfaceId}
              />
            )}
            description={t("Choose the launch destination. The last opened surface is restored when available.")}
            label={t("Open on launch")}
          />
          <OcSettingsRow {...settingsTargetProps("general.internal-runs")}
            control={(
              <OcSwitch
                checked={preferences.showInternalRuns}
                label={t("Show internal runs")}
                onCheckedChange={(showInternalRuns) => setClientPreferences({ showInternalRuns })}
              />
            )}
            description={t("Include runs inside the Octopus OS scope that have no exact client interface. They open read-only and show artifact movement activity.")}
            label={t("Internal runs")}
          />
          <OcSettingsRow {...settingsTargetProps("general.task-pane-width")}
            control={(
              <OcSlider
                className="settings-slider-control"
                formatValue={(value) => `${value}%`}
                label={t("Task pane width")}
                max={68}
                min={28}
                onChange={(secondaryTaskPaneWidthPercent) => setClientPreferences({ secondaryTaskPaneWidthPercent })}
                step={1}
                value={preferences.secondaryTaskPaneWidthPercent}
              />
            )}
            description={t("Set the default width of the task pane. Dragging the divider updates the same preference.")}
            label={t("Task pane width")}
          />
        </OcCard>
      </OcGroup>

      <OcGroup title={t("Composer")} description={t("These controls change the local chat client.")}>
        <OcCard>
          <OcSettingsRow {...settingsTargetProps("general.send-shortcut")}
            control={(
              <OcSelect<SendShortcut>
                label={t("Send shortcut")}
                onChange={(sendShortcut) => setClientPreferences({ sendShortcut })}
                options={[
                  { value: "enter", label: "Enter" },
                  { value: "cmd-if-multiline", label: t("⌘ Enter for multiline prompts") },
                  { value: "cmd-always", label: t("⌘ Enter always") },
                ]}
                value={preferences.sendShortcut}
              />
            )}
            description={t("Choose when Enter sends a prompt or inserts a new line.")}
            label={t("Send shortcut")}
          />
          <OcSettingsRow {...settingsTargetProps("general.spell-check")}
            control={(
              <OcSwitch
                checked={preferences.spellcheckEnabled}
                label={t("Spell check")}
                onCheckedChange={(spellcheckEnabled) => setClientPreferences({ spellcheckEnabled })}
              />
            )}
            description={t("Use the operating system dictionary and suggestions in the task composer.")}
            label={t("Spell check")}
          />
          <OcSettingsRow {...settingsTargetProps("general.active-reply")}
            control={<span className="text-sm text-token-text-secondary">{t("Steer current reply")}</span>}
            description={t("Send steers the current reply immediately. To queue a message, right-click Send or use the queue shortcut.")}
            label={t("While a run is active")}
          />
          <OcSettingsRow {...settingsTargetProps("general.work-mode")}
            control={(
              <OcSelect<"detailed" | "concise">
                label={t("Technical detail")}
                onChange={(technicalDetailLevel) => setClientPreferences({ technicalDetailLevel })}
                options={[
                  { value: "detailed", label: t("Detailed") },
                  { value: "concise", label: t("Concise") },
                ]}
                value={preferences.technicalDetailLevel}
              />
            )}
            description={t("Detailed shows projected reasoning, tools, plans, searches, and hooks inline. Concise keeps the same evidence available inside a collapsed activity group.")}
            label={t("Work mode")}
          />
        </OcCard>
      </OcGroup>

      <OcGroup
        title={t("Default provider interface")}
        description={t("New tasks inherit Home's declared provider unless you explicitly choose another interface here.")}
      >
        <OcCard>
          <OcSettingsRow {...settingsTargetProps("general.provider")}
            control={(
              <OcSelect<string>
                className="settings-provider-select"
                disabled={providerState.loading || providerOptions.length === 0}
                error={providerState.error || (storedProviderMissing ? "This saved interface is unavailable. Choose a declared interface or Inherit from Home." : undefined)}
                label={t("Default provider interface")}
                onChange={selectProvider}
                options={providerOptions}
                placeholder={t(providerState.loading ? "Reading registry…" : "Select an interface")}
                value={providerInterfaceId}
              />
            )}
            description={t(providerInterfaceId
              ? "This exact interface id is stored as the chat default."
              : "No override is stored. New tasks inherit the provider and reasoning effort projected from Home.")}
            label={t("Provider")}
          />
          {selectedProvider ? <ProviderSummary provider={selectedProvider} compact /> : null}
        </OcCard>
      </OcGroup>

      <OcGroup title={t("Application")} description={t("Launch behavior for the desktop client.")}>
        <OcCard>
          <OcSettingsRow {...settingsTargetProps("general.on-launch")}
            control={<OcStatus label={t("Restore last surface")} tone="neutral" />}
            description={t("The client reopens the surface that was active when it closed.")}
            label={t("On launch")}
          />
          <OcSettingsRow {...settingsTargetProps("general.open-at-login")}
            control={accessProfile === "live" ? (
              <OcSwitch
                checked={loginItem.enabled}
                disabled={loginItem.loading || !loginItem.supported}
                label={t("Open at login")}
                onCheckedChange={(enabled) => void setOpenAtLogin(enabled)}
              />
            ) : <OcStatus label={t("Administrator only")} tone="muted" />}
            description={t("Ask the operating system to launch the packaged Octopus application after sign-in.")}
            label={t("Open at login")}
            meta={accessProfile === "live" && !loginItem.loading && !loginItem.supported ? t("Available in packaged builds.") : undefined}
          />
          <OcSettingsRow {...settingsTargetProps("general.keep-awake")}
            control={(
              <OcSwitch
                checked={preferences.keepAwakeDuringRuns}
                label="Keep awake during runs"
                onCheckedChange={(keepAwakeDuringRuns) => setClientPreferences({ keepAwakeDuringRuns })}
              />
            )}
            description={t("Prevent the system from sleeping while a run is executing.")}
            label={t("Keep awake")}
          />
        </OcCard>
      </OcGroup>
      {accessProfile === "live" ? (
        <OcGroup title={t("Setup")} description={t("Share this Home's structure or start another Octopus from it.")}>
          <OcCard>
            <OcSettingsRow {...settingsTargetProps("general.export-setup")}
              control={(
                <OcButton busy={setupExport.busy} disabled={setupExport.busy || extensions.loading} onClick={() => void exportHomeSetup()}>
                  {t("Export setup…")}
                </OcButton>
              )}
              description={t("Save the space, its projects and the capabilities each project uses as a file. Another Octopus imports it on the first step of setup. Keys, accounts, tasks and history stay here.")}
              label={t("Setup file")}
              meta={setupExport.note || undefined}
            />
          </OcCard>
        </OcGroup>
      ) : null}
      <OcGroup title={t("Notifications")}>
        <OcCard>
          <MarkActivitySettingsRow />
          <NotificationSoundSettingsRow />
        </OcCard>
      </OcGroup>
    </section>
  );
}
