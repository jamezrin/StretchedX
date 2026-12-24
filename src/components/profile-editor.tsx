import { Check, Clipboard, ExternalLink, Gamepad2, Play, Save, Trash2, Zap } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";

import { AppErrorDetails } from "@/components/app-error-details";
import { ProgramsField } from "@/components/programs-field";
import {
  AlertDialog, AlertDialogAction, AlertDialogCancel, AlertDialogContent,
  AlertDialogDescription, AlertDialogFooter, AlertDialogHeader, AlertDialogTitle,
  AlertDialogTrigger,
} from "@/components/ui/alert-dialog";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Field, FieldDescription, FieldError, FieldGroup, FieldLabel, FieldLegend, FieldSet,
} from "@/components/ui/field";
import { Separator } from "@/components/ui/separator";
import {
  Select, SelectContent, SelectGroup, SelectItem, SelectTrigger, SelectValue,
} from "@/components/ui/select";
import { Spinner } from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { commonRefreshRates, commonResolutions, defaultDisplay } from "@/lib/displays";
import {
  deriveResolutionFacts, sameResolution,
  type EditableDisplaySettings, type Resolution, type ScalingMode,
} from "@/lib/profile-math";
import {
  applyShape, availableShapes, deriveShape, moveToScreen, shapeResolution, withSupportedRefresh,
  type ProfileShape, type Screen,
} from "@/lib/shapes";
import {
  normalizeAppError, type AppError, type AppStatus, type Display, type GameProfile,
  type Program,
} from "@/lib/tauri";

type ProfileEditorProps = {
  profile: GameProfile;
  draft: GameProfile;
  displays: Display[];
  status: AppStatus;
  onDraftChange: (profile: GameProfile) => void;
  onSave: (profile: GameProfile) => Promise<void>;
  onDelete: (profileId: string) => Promise<void>;
  onApply: (profileId: string) => Promise<void>;
  onTest: (profileId: string) => Promise<void>;
  onGamescopeLaunchOptions: (settings: EditableDisplaySettings) => Promise<string>;
  onLaunchSteamGame: (appId: number) => Promise<void>;
  onBrowseForProgram: (profile: GameProfile) => Promise<Program | null>;
};

type GeneratedLaunchOptions = {
  fingerprint: string;
  options: string;
};

const scalingOptions: Array<{ value: ScalingMode; label: string }> = [
  { value: "stretch", label: "Stretch" }, { value: "fit", label: "Fit" },
  { value: "fill", label: "Fill" }, { value: "integer", label: "Integer" },
  { value: "native", label: "Native" },
];
const scalingCapability = (status: AppStatus, mode: ScalingMode) =>
  status.capabilities[
    `scaling${mode[0].toUpperCase()}${mode.slice(1)}` as
      | "scalingStretch" | "scalingFit" | "scalingFill" | "scalingInteger" | "scalingNative"
  ];
const signedPercent = (value: number) => {
  const formatted = Number.isInteger(value) ? value.toFixed(0) : value.toFixed(1);
  return `${value < 0 ? "−" : value > 0 ? "+" : ""}${Math.abs(Number(formatted))}%`;
};
const resolutionKey = (resolution: Resolution) => `${resolution.width}x${resolution.height}`;
const parseResolution = (value: string): Resolution => {
  const [width, height] = value.split("x").map(Number);
  return { width, height };
};
const uniqueResolutions = (resolutions: Resolution[]) =>
  [...new Map(resolutions.map((resolution) => [resolutionKey(resolution), resolution])).values()]
    .sort((left, right) => left.width - right.width || left.height - right.height);

function validateDraft(status: AppStatus, draft: GameProfile, displays: Display[]) {
  const launchOnly = status.backend.kind === "gamescope" && status.capabilities.launchWrapping;
  return {
    program: !launchOnly && draft.game.executableMatchers.length === 0
      ? "Choose the program that starts when you play this game." : null,
    target: status.capabilities.physicalSwitching &&
      !displays.some((display) => display.id === draft.targetDisplayId)
      ? "Select an available monitor before saving this profile." : null,
  };
}

export function ProfileEditor({
  profile, draft, displays, status, onDraftChange, onSave, onDelete, onApply,
  onTest, onGamescopeLaunchOptions, onLaunchSteamGame, onBrowseForProgram,
}: ProfileEditorProps) {
  const [pendingAction, setPendingAction] = useState<string | null>(null);
  const [actionError, setActionError] = useState<AppError | null>(null);
  const [generatedLaunchOptions, setGeneratedLaunchOptions] = useState<GeneratedLaunchOptions | null>(null);
  const [customRequested, setCustomRequested] = useState(false);
  const [deleteOpen, setDeleteOpen] = useState(false);
  const [deletePending, setDeletePending] = useState(false);
  const [deleteError, setDeleteError] = useState<AppError | null>(null);
  const launchOnly = status.backend.kind === "gamescope" && status.capabilities.launchWrapping;
  const steamAppId = draft.game.steamAppId;
  const launchFingerprint = JSON.stringify({
    profileId: profile.id,
    backend: status.backend,
    capabilities: status.capabilities,
    settings: draft.displaySettings,
  });
  const launchGeneration = useRef(0);
  const previousLaunchFingerprint = useRef(launchFingerprint);
  const launchOptions = generatedLaunchOptions?.fingerprint === launchFingerprint
    ? generatedLaunchOptions.options
    : null;
  const display = displays.find((item) => item.id === draft.targetDisplayId)
    ?? (launchOnly && draft.targetDisplayId === "" ? defaultDisplay(displays) : undefined);
  const screenOf = (item: Display | undefined): Screen => ({
    native: item?.nativeResolution ?? draft.displaySettings.outputResolution,
    modes: item?.availableModes ?? [],
    anyGameSize: launchOnly,
  });
  const screen = screenOf(display);
  const shapes = availableShapes(screen);
  const validation = validateDraft(status, draft, displays);
  const invalid = validation.program !== null || validation.target !== null;
  const dirty = JSON.stringify(profile) !== JSON.stringify(draft);
  const saveHelp = invalid ? "profile-save-help" : pendingAction !== null
    ? "profile-action-pending-help" : !dirty ? "profile-saved-help" : undefined;
  const shape = customRequested ? "custom" : deriveShape(draft.displaySettings, screen);
  const facts = deriveResolutionFacts({
    game: [draft.displaySettings.gameResolution.width, draft.displaySettings.gameResolution.height],
    output: [draft.displaySettings.outputResolution.width, draft.displaySettings.outputResolution.height],
  });
  const { gameResolution, outputResolution, refreshRateMillihertz } = draft.displaySettings;
  const monitorResolutions = display ? display.availableModes.map((mode) => mode.resolution)
    : launchOnly ? commonResolutions : [];
  const outputResolutions = uniqueResolutions([outputResolution, ...monitorResolutions]);
  const gameResolutions = uniqueResolutions([
    gameResolution, ...monitorResolutions,
    ...shapes.map((candidate) => shapeResolution(candidate, screen)!),
  ]);
  const monitorRates = display
    ? display.availableModes
        .filter((mode) => sameResolution(mode.resolution, outputResolution))
        .map((mode) => mode.refreshRateMillihertz)
    : launchOnly ? commonRefreshRates : [];
  const refreshRates = [...new Set([refreshRateMillihertz ?? [], monitorRates].flat())]
    .sort((left, right) => left - right);
  const missingMode = (resolution: Resolution) => status.capabilities.physicalSwitching && display &&
    !display.availableModes.some((mode) => sameResolution(mode.resolution, resolution))
    ? `${display.name} has no ${resolution.width} × ${resolution.height} mode. Choose another resolution.`
    : null;

  useEffect(() => {
    if (previousLaunchFingerprint.current === launchFingerprint) return;
    previousLaunchFingerprint.current = launchFingerprint;
    launchGeneration.current += 1;
    setGeneratedLaunchOptions(null);
  }, [launchFingerprint]);

  const updateDraft = (update: (current: GameProfile) => GameProfile) => onDraftChange(update(draft));
  const updateSettings = (update: (current: EditableDisplaySettings) => EditableDisplaySettings) => {
    updateDraft((current) => ({ ...current, displaySettings: update(current.displaySettings) }));
  };
  const profileForBackend = (): GameProfile => launchOnly ? {
    ...draft,
    automationRules: { applyOnProcessStart: false, restoreOnFinalProcessExit: false },
    enabled: false,
  } : draft;
  const saveDraft = async () => {
    if (invalid) throw {
      category: "validation", code: "invalid_profile_fields",
      message: validation.program ?? validation.target ?? "Check the profile fields.",
      platformCode: null,
    } satisfies AppError;
    const prepared = profileForBackend();
    await onSave(prepared);
    if (prepared !== draft) onDraftChange(prepared);
  };
  const runAction = async (
    name: string, action: () => Promise<void>, message: string, saveFirst = false,
  ) => {
    setPendingAction(name);
    setActionError(null);
    try {
      if (saveFirst && dirty) await saveDraft();
      await action();
      toast.success(message);
    } catch (error) {
      setActionError(normalizeAppError(error));
    } finally {
      setPendingAction(null);
    }
  };
  const setResolution = (kind: "gameResolution" | "outputResolution", value: string) => {
    const resolution = parseResolution(value);
    updateSettings((current) => {
      // Without a detected monitor, the output is how the user says what their monitor is.
      if (kind === "outputResolution" && !display && shape !== "custom") {
        return moveToScreen(shape, current, { ...screen, native: resolution }, status.capabilities);
      }
      return withSupportedRefresh({ ...current, [kind]: resolution }, screen.modes);
    });
  };
  const selectDisplay = (displayId: string) => {
    const nextDisplay = displays.find((candidate) => candidate.id === displayId);
    if (!nextDisplay) return;
    updateDraft((current) => ({
      ...current,
      targetDisplayId: displayId,
      displaySettings: moveToScreen(
        shape, current.displaySettings, screenOf(nextDisplay), status.capabilities,
      ),
    }));
  };
  const canChangeShape = status.capabilities.gameResolution && status.capabilities.outputResolution;
  const shapeOptions: Array<{ value: ProfileShape; label: string; supported: boolean }> = [
    { value: "native", label: "Native", supported: canChangeShape },
    ...shapes.map((value) => ({
      value, label: value,
      supported: canChangeShape && (status.capabilities.scalingStretch || status.capabilities.scalingFit),
    })),
    { value: "custom", label: "Custom", supported: true },
  ];

  return (
    <article className="profile-editor">
      <header className="profile-header">
        <div>
          <div className="profile-title-line"><h1>{draft.game.name}</h1>{dirty ? <Badge variant="outline">Unsaved changes</Badge> : null}</div>
          <ProgramsField
            label={launchOnly ? "Program (optional)" : "Program"}
            programs={draft.game.executableMatchers.map((matcher) => matcher.executableName)}
            problem={validation.program}
            onBrowse={status.capabilities.physicalSwitching ? () => onBrowseForProgram(draft) : undefined}
            onChange={(programs) => updateDraft((current) => ({
              ...current,
              game: {
                ...current.game,
                executableMatchers: programs.map((executableName) => ({ executableName })),
              },
              enabled: !launchOnly && programs.length > 0,
            }))}
          />
        </div>
        <Button
          variant="outline" onClick={() => void runAction("save", saveDraft, "Changes saved.")}
          disabled={pendingAction !== null || !dirty || invalid}
          aria-describedby={saveHelp}
        >
          {pendingAction === "save" ? <Spinner data-icon="inline-start" /> : <Save data-icon="inline-start" />}
          Save changes
        </Button>
      </header>
      {invalid ? <p id="profile-save-help" className="sr-only">Resolve the invalid profile fields before saving.</p> : null}
      <p id="profile-action-pending-help" className="sr-only">Wait for the current profile action to finish.</p>
      <p id="profile-saved-help" className="sr-only">This profile has no unsaved changes.</p>
      <Separator />
      {actionError ? (
        <Alert variant="destructive"><Zap aria-hidden="true" /><AlertTitle>Profile action failed</AlertTitle>
          <AlertDescription><AppErrorDetails error={actionError} /></AlertDescription></Alert>
      ) : null}

      <FieldGroup className="profile-fields">
        <Field orientation="horizontal">
          <FieldLabel id="shape-label">Shape</FieldLabel>
          <ToggleGroup
            type="single" value={shape} aria-labelledby="shape-label" variant="outline" spacing={0}
            onValueChange={(value) => {
              if (!value) return;
              const nextShape = value as ProfileShape;
              setCustomRequested(nextShape === "custom");
              updateSettings((current) => applyShape(nextShape, current, screen, status.capabilities));
            }}
          >
            {shapeOptions.map((option) => (
              <ToggleGroupItem
                key={option.value} value={option.value} disabled={!option.supported}
                aria-describedby={!option.supported ? "shape-capability-help" : undefined}
              >{option.label}</ToggleGroupItem>
            ))}
          </ToggleGroup>
          {shapeOptions.some((option) => !option.supported) ? (
            <FieldDescription id="shape-capability-help">{status.backend.name} cannot change the picture&apos;s shape.</FieldDescription>
          ) : null}
        </Field>

        <ModeField
          label="Game Resolution" value={gameResolution}
          resolutions={gameResolutions} disabled={!status.capabilities.gameResolution}
          problem={missingMode(gameResolution)}
          description={`${status.backend.name} cannot set game resolution.`}
          onChange={(value) => setResolution("gameResolution", value)}
        />
        <ModeField
          label="Output Resolution" value={outputResolution}
          resolutions={outputResolutions} disabled={!status.capabilities.outputResolution}
          problem={missingMode(outputResolution)}
          description={`${status.backend.name} cannot set output resolution.`}
          onChange={(value) => setResolution("outputResolution", value)}
        />

        <Field orientation="horizontal">
          <FieldLabel id="scaling-label">Scaling</FieldLabel>
          <ToggleGroup
            type="single" value={draft.displaySettings.scalingMode} aria-labelledby="scaling-label"
            variant="outline" spacing={0}
            onValueChange={(value) => {
              if (!value || !scalingCapability(status, value as ScalingMode)) return;
              updateSettings((current) => ({ ...current, scalingMode: value as ScalingMode }));
            }}
          >
            {scalingOptions.map((option) => (
              <ToggleGroupItem
                key={option.value} value={option.value} disabled={!scalingCapability(status, option.value)}
                aria-describedby={!scalingCapability(status, option.value) ? "scaling-capability-help" : undefined}
              >{option.label}</ToggleGroupItem>
            ))}
          </ToggleGroup>
          {scalingOptions.some((option) => !scalingCapability(status, option.value)) ? (
            <FieldDescription id="scaling-capability-help">Unavailable scaling modes are not supported by {status.backend.name}.</FieldDescription>
          ) : null}
          {status.capabilities.physicalSwitching && draft.displaySettings.scalingMode === "stretch" ? (
            <FieldDescription id="windows-stretch-help">
              Stretch uses your existing GPU or monitor scaling configuration; Stretched X does not control vendor scaling policy.
            </FieldDescription>
          ) : null}
        </Field>

        <Field orientation="horizontal" data-disabled={!status.capabilities.refreshRate}>
          <FieldLabel>Refresh Rate</FieldLabel>
          <Select
            value={draft.displaySettings.refreshRateMillihertz === null ? "system" : String(draft.displaySettings.refreshRateMillihertz)}
            onValueChange={(value) => updateSettings((current) => ({
              ...current, refreshRateMillihertz: value === "system" ? null : Number(value),
            }))}
            disabled={!status.capabilities.refreshRate}
          >
            <SelectTrigger aria-label="Refresh Rate" aria-describedby={!status.capabilities.refreshRate ? "refresh-rate-help" : undefined}><SelectValue /></SelectTrigger>
            <SelectContent><SelectGroup>
              <SelectItem value="system">System default</SelectItem>
              {refreshRates.map((rate) => <SelectItem key={rate} value={String(rate)}>{rate / 1000} Hz</SelectItem>)}
            </SelectGroup></SelectContent>
          </Select>
          {!status.capabilities.refreshRate ? <FieldDescription id="refresh-rate-help">{status.backend.name} cannot set refresh rate.</FieldDescription> : null}
        </Field>

        {status.capabilities.physicalSwitching || (launchOnly && displays.length > 0) ? (
          <Field orientation="horizontal" data-invalid={validation.target !== null}>
            <FieldLabel>Monitor</FieldLabel>
            <Select value={display?.id ?? ""} onValueChange={selectDisplay}>
              <SelectTrigger aria-label="Monitor" aria-invalid={validation.target !== null} aria-describedby={validation.target ? "target-display-error" : undefined}><SelectValue placeholder="Select a monitor" /></SelectTrigger>
              <SelectContent><SelectGroup>{displays.map((item) => <SelectItem key={item.id} value={item.id}>{item.name}</SelectItem>)}</SelectGroup></SelectContent>
            </Select>
            {validation.target ? <FieldError id="target-display-error">{validation.target}</FieldError> : null}
          </Field>
        ) : null}
      </FieldGroup>

      <Separator />
      <FieldSet className="automation-fields" data-disabled={launchOnly}>
        <FieldLegend>Automation</FieldLegend>
        <FieldGroup>
          <Field orientation="horizontal">
            <Switch
              id="apply-on-start" checked={draft.automationRules.applyOnProcessStart}
              disabled={launchOnly} aria-describedby={launchOnly ? "gamescope-automation-help" : undefined}
              onCheckedChange={(checked) => updateDraft((current) => ({
                ...current, automationRules: { ...current.automationRules, applyOnProcessStart: checked },
              }))}
            /><FieldLabel htmlFor="apply-on-start">Apply when game starts</FieldLabel>
          </Field>
          <Field orientation="horizontal">
            <Switch
              id="restore-on-exit" checked={draft.automationRules.restoreOnFinalProcessExit}
              disabled={launchOnly} aria-describedby={launchOnly ? "gamescope-automation-help" : undefined}
              onCheckedChange={(checked) => updateDraft((current) => ({
                ...current, automationRules: { ...current.automationRules, restoreOnFinalProcessExit: checked },
              }))}
            /><FieldLabel htmlFor="restore-on-exit">Restore when game exits</FieldLabel>
          </Field>
        </FieldGroup>
        {launchOnly ? <FieldDescription id="gamescope-automation-help">Gamescope profiles are launch-only. Add the generated options in Steam instead of using background display automation.</FieldDescription> : null}
      </FieldSet>

      <Separator />
      <section className="derived-facts" aria-labelledby="derived-heading">
        <h2 id="derived-heading">Derived</h2>
        <dl>
          <div><dt>Aspect ratio</dt><dd>{facts.aspectRatio}</dd></div>
          <div><dt>Horizontal stretch</dt><dd>{facts.horizontalStretch.toFixed(3)}×</dd></div>
          <div><dt>Rendered megapixels</dt><dd>{facts.gameMegapixels.toFixed(2)} Mpx</dd></div>
          <div><dt>Native megapixels</dt><dd>{facts.outputMegapixels.toFixed(2)} Mpx</dd></div>
          <div><dt>Pixel reduction</dt><dd>{signedPercent(facts.renderedPixelDeltaPercent)}</dd></div>
        </dl>
      </section>

      {launchOnly ? (
        <section className="gamescope-launch" aria-labelledby="gamescope-launch-heading">
          <div><h2 id="gamescope-launch-heading">Launch with Gamescope</h2><p>Generate the exact Steam launch options for this profile.</p></div>
          <Button
            variant="outline" disabled={pendingAction !== null}
            aria-describedby={pendingAction !== null ? "profile-action-pending-help" : undefined}
            onClick={() => {
              const generation = ++launchGeneration.current;
              const fingerprint = launchFingerprint;
              setPendingAction("launch-options"); setActionError(null);
              void onGamescopeLaunchOptions(draft.displaySettings).then((options) => {
                if (launchGeneration.current === generation) {
                  setGeneratedLaunchOptions({ fingerprint, options });
                }
              })
                .catch((error) => {
                  if (launchGeneration.current === generation) {
                    setActionError(normalizeAppError(error));
                  }
                })
                .finally(() => setPendingAction(null));
            }}
          >
            {pendingAction === "launch-options" ? <Spinner data-icon="inline-start" /> : <Gamepad2 data-icon="inline-start" />}
            Generate launch options
          </Button>
          {launchOptions ? (
            <div className="launch-options-result">
              <code>{launchOptions}</code>
              <Button
                variant="outline"
                onClick={() => {
                  void writeText(launchOptions).then(() => toast.success("Launch options copied."))
                    .catch((error) => setActionError(normalizeAppError(error)));
                }}
              ><Clipboard data-icon="inline-start" /> Copy launch options</Button>
              {steamAppId !== null ? (
                <div className="steam-launch-action">
                  <p>Steam game URI: <code>{`steam://rungameid/${steamAppId}`}</code>. Copy the options into the game&apos;s Steam Properties, then open the game in Steam.</p>
                  <Button
                    variant="outline"
                    disabled={pendingAction !== null}
                    aria-describedby={pendingAction !== null ? "profile-action-pending-help" : undefined}
                    onClick={() => void runAction(
                      "steam-launch",
                      () => onLaunchSteamGame(steamAppId),
                      `Opening ${draft.game.name} in Steam.`,
                    )}
                  >
                    {pendingAction === "steam-launch" ? <Spinner data-icon="inline-start" /> : <ExternalLink data-icon="inline-start" />}
                    Open in Steam
                  </Button>
                </div>
              ) : <p>Copy the options into the game&apos;s Steam Properties, then launch it from Steam.</p>}
            </div>
          ) : null}
        </section>
      ) : null}

      <footer className="profile-actions">
        <AlertDialog open={deleteOpen} onOpenChange={(open) => !deletePending && setDeleteOpen(open)}>
          <AlertDialogTrigger asChild><Button variant="destructive"><Trash2 data-icon="inline-start" />Delete profile</Button></AlertDialogTrigger>
          <AlertDialogContent>
            <AlertDialogHeader><AlertDialogTitle>Delete {draft.game.name}?</AlertDialogTitle><AlertDialogDescription>This permanently removes the profile.</AlertDialogDescription></AlertDialogHeader>
            {deleteError ? <Alert variant="destructive"><Zap aria-hidden="true" /><AlertTitle>Profile could not be deleted</AlertTitle><AlertDescription><AppErrorDetails error={deleteError} /></AlertDescription></Alert> : null}
            <AlertDialogFooter>
              <AlertDialogCancel disabled={deletePending} aria-describedby={deletePending ? "delete-pending-help" : undefined}>Cancel</AlertDialogCancel>
              <AlertDialogAction
                variant="destructive" disabled={deletePending}
                aria-describedby={deletePending ? "delete-pending-help" : undefined}
                onClick={(event) => {
                  event.preventDefault(); setDeletePending(true); setDeleteError(null);
                  void onDelete(draft.id).then(() => setDeleteOpen(false))
                    .catch((error) => setDeleteError(normalizeAppError(error)))
                    .finally(() => setDeletePending(false));
                }}
              >{deletePending ? <Spinner data-icon="inline-start" /> : null} Delete profile</AlertDialogAction>
            </AlertDialogFooter>
            <p id="delete-pending-help" className="sr-only">Wait while the profile is being deleted.</p>
          </AlertDialogContent>
        </AlertDialog>
        {status.capabilities.physicalSwitching ? (
          <div>
            <Button
              variant="outline"
              onClick={() => void runAction("test", () => onTest(draft.id), "Profile test started.", true)}
              disabled={pendingAction !== null || !status.capabilities.snapshotRestoration || invalid}
              aria-describedby={!status.capabilities.snapshotRestoration ? "test-capability-help" : invalid ? "profile-save-help" : pendingAction !== null ? "profile-action-pending-help" : undefined}
            >{pendingAction === "test" ? <Spinner data-icon="inline-start" /> : <Play data-icon="inline-start" />} Test profile</Button>
            {!status.capabilities.snapshotRestoration ? <span id="test-capability-help" className="sr-only">Safe restoration is unavailable, so profile testing is disabled.</span> : null}
            <Button
              onClick={() => void runAction("apply", () => onApply(draft.id), "Profile applied.", true)}
              disabled={pendingAction !== null || invalid} aria-describedby={invalid ? "profile-save-help" : pendingAction !== null ? "profile-action-pending-help" : undefined}
            >{pendingAction === "apply" ? <Spinner data-icon="inline-start" /> : <Check data-icon="inline-start" />} Apply profile</Button>
          </div>
        ) : null}
      </footer>
    </article>
  );
}

type ModeFieldProps = {
  label: string;
  value: Resolution;
  resolutions: Resolution[];
  disabled: boolean;
  description: string;
  problem: string | null;
  onChange: (value: string) => void;
};

function ModeField({
  label, value, resolutions, disabled, description, problem, onChange,
}: ModeFieldProps) {
  const descriptionId = `${label.toLowerCase().replaceAll(" ", "-")}-help`;
  const problemId = `${label.toLowerCase().replaceAll(" ", "-")}-problem`;
  return (
    <Field orientation="horizontal" data-disabled={disabled} data-invalid={problem !== null}>
      <FieldLabel>{label}</FieldLabel>
      <Select value={resolutionKey(value)} onValueChange={onChange} disabled={disabled}>
        <SelectTrigger
          aria-label={label} aria-invalid={problem !== null}
          aria-describedby={disabled ? descriptionId : problem ? problemId : undefined}
        ><SelectValue /></SelectTrigger>
        <SelectContent><SelectGroup>{resolutions.map((resolution) => (
          <SelectItem key={resolutionKey(resolution)} value={resolutionKey(resolution)}>{resolution.width} × {resolution.height}</SelectItem>
        ))}</SelectGroup></SelectContent>
      </Select>
      {disabled ? <FieldDescription id={descriptionId}>{description}</FieldDescription> : null}
      {!disabled && problem ? <FieldError id={problemId}>{problem}</FieldError> : null}
    </Field>
  );
}
