import { useEffect, useState } from "react";
import { loadChatExecutionContexts, loadChatRuns, type ChatExecutionContext, type ChatRun } from "../../chatRuns";
import { useClientText } from "../../clientLanguage";
import { OcButton, OcCard, OcGroup, OcSelect, OcSettingsRow } from "../../design-system/components";
import { mutateOctopusOsWorkspace } from "../../projectionClient";
import { useProjectionGeneration, useProjectionStructureGeneration } from "../../projectionLive";
import { providerDefaultReasoningEffort, providerForExecutionContext } from "../chat/chatWorkspaceCapabilities";
import { settingsTargetProps } from "./settingsCatalog";
import type { ProviderState } from "./SettingsProviderState";

export function HomeModelSetting({ providerState }: { providerState: ProviderState }) {
  const t = useClientText();
  const generation = useProjectionGeneration();
  const structure = useProjectionStructureGeneration();
  const [home, setHome] = useState<ChatRun | null>();
  const [contexts, setContexts] = useState<ChatExecutionContext[]>();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [saved, setSaved] = useState(false);
  const [draft, setDraft] = useState<{ current: string; model: string }>();

  useEffect(() => {
    let active = true;
    void loadChatRuns().then((runs) => {
      const homes = runs.filter((run) => run.clientSurfaceRole === "home" && run.writable && run.eeId === run.osRootEeId);
      if (active) setHome(homes.length === 1 ? homes[0] : null);
    }).catch((failure) => { if (active) setError(String(failure.message ?? failure)); });
    return () => { active = false; };
  }, [generation]);
  useEffect(() => {
    let active = true;
    void loadChatExecutionContexts().then((result) => {
      if (active) setContexts(result);
    }).catch((failure) => {
      if (active) {
        setContexts([]);
        setError(String(failure.message ?? failure));
      }
    });
    return () => { active = false; };
  }, [structure]);

  const declaredProvider = providerState.providers.find((entry) => entry.id === home?.providerInterfaceId);
  const worker = contexts?.find((context) => context.eeId === home?.eeId)?.workers
    .find((candidate) => candidate.id === home?.workerChoiceInterfaceId);
  const provider = declaredProvider && worker ? providerForExecutionContext(declaredProvider, worker) : null;
  const choices = provider?.models.filter((model) => model.showInPicker) ?? [];
  const options: { value: string; label: string; disabled?: boolean }[] = choices.map((model) => ({ value: model.model, label: model.displayName }));
  if (home?.providerModel && !options.some((option) => option.value === home.providerModel)) {
    options.unshift({ value: home.providerModel, label: home.providerModel, disabled: true });
  }
  const value = draft?.current === home?.providerModel ? draft?.model : home?.providerModel;
  const selected = choices.find((model) => model.model === value);

  async function save() {
    if (!home || !provider || !selected || busy) return;
    setBusy(true);
    setError("");
    setSaved(false);
    try {
      await mutateOctopusOsWorkspace({
        action: "configure_home_model",
        runId: home.runId,
        providerInterfaceId: provider.id,
        expectedModel: home.providerModel,
        providerModel: selected.model,
        reasoningEffort: providerDefaultReasoningEffort(provider, selected.model),
        serviceTier: selected.defaultServiceTier || "default",
      });
      const runs = await loadChatRuns();
      setHome(runs.find((run) => run.runId === home.runId) ?? null);
      setDraft(undefined);
      setSaved(true);
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    } finally {
      setBusy(false);
    }
  }

  const unavailable = home === undefined || contexts === undefined || providerState.loading
    ? t("Loading Home model…")
    : !home ? t("No Home model is configured.")
    : home.turnOpen ? t("Wait for the current Home reply to finish.")
    : choices.length === 0 ? t("No selectable models are available.") : undefined;

  return (
    <OcGroup title={t("Home model")} description={t("Choose a model offered by Home’s current provider. The next message uses your saved choice.")}>
      <OcCard>
        <OcSettingsRow {...settingsTargetProps("general.home-model")} label={declaredProvider?.label || t("Home model")}
          meta={unavailable || (saved ? t("Home model saved.") : undefined)}
          control={<div className="flex flex-wrap items-center justify-end gap-2">
            <OcSelect<string> label={t("Home model")} options={options} value={value ?? ""}
              disabled={busy || !choices.length || home?.turnOpen}
              onChange={(model) => {
                setDraft({ current: home?.providerModel ?? "", model });
                setSaved(false);
                setError("");
              }} />
            <OcButton busy={busy} disabled={busy || home?.turnOpen || !selected || selected.model === home?.providerModel}
              onClick={() => void save()}>{t("Save model")}</OcButton>
          </div>} />
        {error || declaredProvider?.modelCatalogError ? <p className="px-3 pb-3 text-token-error-foreground" role="alert">{t(error || declaredProvider?.modelCatalogError || "")}</p> : null}
      </OcCard>
    </OcGroup>
  );
}
