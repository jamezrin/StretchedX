import { Check, Play, Save, Trash2, Zap } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
  AlertDialogTrigger,
} from "@/components/ui/alert-dialog";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import {
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
  FieldLegend,
  FieldSet,
} from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Separator } from "@/components/ui/separator";
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Spinner } from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import {
  applyProfilePreset,
  deriveProfilePreset,
  deriveResolutionFacts,
  type ScalingMode,
} from "@/lib/profile-math";
import {
  normalizeAppError,
  type AppStatus,
  type Display,
  type GameProfile,
} from "@/lib/tauri";

type ProfileEditorProps = {
  profile: GameProfile;
  displays: Display[];
  status: AppStatus;
  onSave: (profile: GameProfile) => Promise<void>;
  onDelete: (profileId: string) => Promise<void>;
  onApply: (profileId: string) => Promise<void>;
  onTest: (profileId: string) => Promise<void>;
};

const dimensionOptions = [960, 1080, 1200, 1280, 1440, 1600, 1920, 2560, 3440, 3840];
const scalingOptions: Array<{ value: ScalingMode; label: string }> = [
  { value: "stretch", label: "Stretch" },
  { value: "fit", label: "Fit" },
  { value: "fill", label: "Fill" },
  { value: "integer", label: "Integer" },
  { value: "native", label: "Native" },
];

const presetOptions = [
  { value: "native", label: "Native" },
  { value: "stretch-4-3", label: "4:3 Stretch" },
  { value: "performance-4-3", label: "Performance 4:3" },
  { value: "custom", label: "Custom" },
] as const;

const scalingCapability = (status: AppStatus, mode: ScalingMode) =>
  status.capabilities[
    `scaling${mode[0].toUpperCase()}${mode.slice(1)}` as
      | "scalingStretch"
      | "scalingFit"
      | "scalingFill"
      | "scalingInteger"
      | "scalingNative"
  ];

const signedPercent = (value: number) => {
  const formatted = Number.isInteger(value) ? value.toFixed(0) : value.toFixed(1);
  return `${value < 0 ? "−" : value > 0 ? "+" : ""}${Math.abs(Number(formatted))}%`;
};

const uniqueNumbers = (values: number[]) =>
  [...new Set(values)].sort((left, right) => left - right);

export function ProfileEditor({
  profile,
  displays,
  status,
  onSave,
  onDelete,
  onApply,
  onTest,
}: ProfileEditorProps) {
  const [draft, setDraft] = useState<GameProfile>(() => structuredClone(profile));
  const [pendingAction, setPendingAction] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const display =
    displays.find((item) => item.id === draft.targetDisplayId) ?? displays[0];
  const nativeResolution = display?.currentMode.resolution ??
    draft.displaySettings.outputResolution;
  const preset = deriveProfilePreset(draft.displaySettings, nativeResolution);
  const facts = deriveResolutionFacts({
    game: [
      draft.displaySettings.gameResolution.width,
      draft.displaySettings.gameResolution.height,
    ],
    output: [
      draft.displaySettings.outputResolution.width,
      draft.displaySettings.outputResolution.height,
    ],
  });
  const widths = uniqueNumbers([
    ...dimensionOptions,
    draft.displaySettings.gameResolution.width,
    draft.displaySettings.outputResolution.width,
  ]);
  const heights = uniqueNumbers([
    ...dimensionOptions,
    draft.displaySettings.gameResolution.height,
    draft.displaySettings.outputResolution.height,
  ]);
  const refreshRates = uniqueNumbers([
    ...(display?.availableModes.map((mode) => mode.refreshRateMillihertz) ?? []),
    draft.displaySettings.refreshRateMillihertz ?? 0,
  ]).filter(Boolean);

  const runAction = async (name: string, action: () => Promise<void>, message: string) => {
    setPendingAction(name);
    setActionError(null);
    try {
      await action();
      toast.success(message);
    } catch (error) {
      setActionError(normalizeAppError(error).message);
    } finally {
      setPendingAction(null);
    }
  };

  const updateResolution = (
    kind: "gameResolution" | "outputResolution",
    dimension: "width" | "height",
    value: string,
  ) => {
    setDraft((current) => ({
      ...current,
      displaySettings: {
        ...current.displaySettings,
        [kind]: {
          ...current.displaySettings[kind],
          [dimension]: Number(value),
        },
      },
    }));
  };

  return (
    <article className="profile-editor">
      <header className="profile-header">
        <div>
          <h1>{draft.game.name}</h1>
          <label className="executable-line" htmlFor="profile-executable">
            <span>Executable:</span>
            <Input
              id="profile-executable"
              aria-label="Executable"
              value={draft.game.executableMatchers[0]?.executableName ?? ""}
              onChange={(event) => {
                const executableName = event.currentTarget.value;
                setDraft((current) => ({
                  ...current,
                  game: {
                    ...current.game,
                    executableMatchers: [
                      { executableName },
                      ...current.game.executableMatchers.slice(1),
                    ],
                  },
                }));
              }}
            />
          </label>
        </div>
        <Button
          variant="outline"
          onClick={() =>
            void runAction("save", () => onSave(draft), "Changes saved.")
          }
          disabled={pendingAction !== null}
        >
          {pendingAction === "save" ? (
            <Spinner data-icon="inline-start" />
          ) : (
            <Save data-icon="inline-start" />
          )}
          Save changes
        </Button>
      </header>

      <Separator />

      {actionError ? (
        <Alert variant="destructive">
          <Zap aria-hidden="true" />
          <AlertTitle>Profile action failed</AlertTitle>
          <AlertDescription>{actionError}</AlertDescription>
        </Alert>
      ) : null}

      <FieldGroup className="profile-fields">
        <Field orientation="horizontal">
          <FieldLabel id="preset-label">Preset</FieldLabel>
          <ToggleGroup
            type="single"
            value={preset}
            onValueChange={(value) => {
              const nextPreset = value as typeof preset;
              if (!nextPreset || nextPreset === "custom") return;
              setDraft((current) => ({
                ...current,
                displaySettings: applyProfilePreset(
                  nextPreset,
                  current.displaySettings,
                  nativeResolution,
                ),
              }));
            }}
            aria-labelledby="preset-label"
            variant="outline"
            spacing={0}
          >
            {presetOptions.map((option) => (
              <ToggleGroupItem key={option.value} value={option.value}>
                {option.label}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </Field>

        <Field orientation="horizontal" data-disabled={!status.capabilities.gameResolution}>
          <FieldLabel>Game Resolution</FieldLabel>
          <div className="resolution-controls">
            <Select
              value={String(draft.displaySettings.gameResolution.width)}
              onValueChange={(value) => updateResolution("gameResolution", "width", value)}
              disabled={!status.capabilities.gameResolution}
            >
              <SelectTrigger aria-label="Game Resolution Width">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  {widths.map((width) => (
                    <SelectItem key={width} value={String(width)}>{width}</SelectItem>
                  ))}
                </SelectGroup>
              </SelectContent>
            </Select>
            <span aria-hidden="true">×</span>
            <Select
              value={String(draft.displaySettings.gameResolution.height)}
              onValueChange={(value) => updateResolution("gameResolution", "height", value)}
              disabled={!status.capabilities.gameResolution}
            >
              <SelectTrigger aria-label="Game Resolution Height">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  {heights.map((height) => (
                    <SelectItem key={height} value={String(height)}>{height}</SelectItem>
                  ))}
                </SelectGroup>
              </SelectContent>
            </Select>
          </div>
          {!status.capabilities.gameResolution ? (
            <FieldDescription>
              {status.backend.name} cannot set game resolution.
            </FieldDescription>
          ) : null}
        </Field>

        <Field orientation="horizontal" data-disabled={!status.capabilities.outputResolution}>
          <FieldLabel>Output Resolution</FieldLabel>
          <div className="resolution-controls">
            <Select
              value={String(draft.displaySettings.outputResolution.width)}
              onValueChange={(value) => updateResolution("outputResolution", "width", value)}
              disabled={!status.capabilities.outputResolution}
            >
              <SelectTrigger aria-label="Output Resolution Width">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  {widths.map((width) => (
                    <SelectItem key={width} value={String(width)}>{width}</SelectItem>
                  ))}
                </SelectGroup>
              </SelectContent>
            </Select>
            <span aria-hidden="true">×</span>
            <Select
              value={String(draft.displaySettings.outputResolution.height)}
              onValueChange={(value) => updateResolution("outputResolution", "height", value)}
              disabled={!status.capabilities.outputResolution}
            >
              <SelectTrigger aria-label="Output Resolution Height">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectGroup>
                  {heights.map((height) => (
                    <SelectItem key={height} value={String(height)}>{height}</SelectItem>
                  ))}
                </SelectGroup>
              </SelectContent>
            </Select>
          </div>
          {!status.capabilities.outputResolution ? (
            <FieldDescription>
              {status.backend.name} cannot set output resolution.
            </FieldDescription>
          ) : null}
        </Field>

        <Field orientation="horizontal">
          <FieldLabel id="scaling-label">Scaling</FieldLabel>
          <ToggleGroup
            type="single"
            value={draft.displaySettings.scalingMode}
            onValueChange={(value) =>
              value
                ? setDraft((current) => ({
                    ...current,
                    displaySettings: {
                      ...current.displaySettings,
                      scalingMode: value as ScalingMode,
                    },
                  }))
                : undefined
            }
            aria-labelledby="scaling-label"
            variant="outline"
            spacing={0}
          >
            {scalingOptions.map((option) => (
              <ToggleGroupItem
                key={option.value}
                value={option.value}
                disabled={!scalingCapability(status, option.value)}
              >
                {option.label}
              </ToggleGroupItem>
            ))}
          </ToggleGroup>
        </Field>

        <Field
          orientation="horizontal"
          data-disabled={!status.capabilities.refreshRate}
        >
          <FieldLabel>Refresh Rate</FieldLabel>
          <Select
            value={String(draft.displaySettings.refreshRateMillihertz ?? "")}
            onValueChange={(value) =>
              setDraft((current) => ({
                ...current,
                displaySettings: {
                  ...current.displaySettings,
                  refreshRateMillihertz: Number(value),
                },
              }))
            }
            disabled={!status.capabilities.refreshRate}
          >
            <SelectTrigger aria-label="Refresh Rate">
              <SelectValue placeholder="System default" />
            </SelectTrigger>
            <SelectContent>
              <SelectGroup>
                {refreshRates.map((rate) => (
                  <SelectItem key={rate} value={String(rate)}>{rate / 1000} Hz</SelectItem>
                ))}
              </SelectGroup>
            </SelectContent>
          </Select>
          {!status.capabilities.refreshRate ? (
            <FieldDescription>
              {status.backend.name} cannot set refresh rate.
            </FieldDescription>
          ) : null}
        </Field>

        <Field orientation="horizontal">
          <FieldLabel>Monitor</FieldLabel>
          <Select
            value={draft.targetDisplayId}
            onValueChange={(value) =>
              setDraft((current) => ({ ...current, targetDisplayId: value }))
            }
          >
            <SelectTrigger aria-label="Monitor">
              <SelectValue placeholder="Select a monitor" />
            </SelectTrigger>
            <SelectContent>
              <SelectGroup>
                {displays.map((item) => (
                  <SelectItem key={item.id} value={item.id}>{item.name}</SelectItem>
                ))}
              </SelectGroup>
            </SelectContent>
          </Select>
        </Field>
      </FieldGroup>

      <Separator />

      <FieldSet className="automation-fields">
        <FieldLegend>Automation</FieldLegend>
        <FieldGroup>
          <Field orientation="horizontal">
            <Switch
              id="apply-on-start"
              checked={draft.automationRules.applyOnProcessStart}
              onCheckedChange={(checked) =>
                setDraft((current) => ({
                  ...current,
                  automationRules: {
                    ...current.automationRules,
                    applyOnProcessStart: checked,
                  },
                }))
              }
            />
            <FieldLabel htmlFor="apply-on-start">Apply when game starts</FieldLabel>
          </Field>
          <Field orientation="horizontal">
            <Switch
              id="restore-on-exit"
              checked={draft.automationRules.restoreOnFinalProcessExit}
              onCheckedChange={(checked) =>
                setDraft((current) => ({
                  ...current,
                  automationRules: {
                    ...current.automationRules,
                    restoreOnFinalProcessExit: checked,
                  },
                }))
              }
            />
            <FieldLabel htmlFor="restore-on-exit">Restore when game exits</FieldLabel>
          </Field>
        </FieldGroup>
      </FieldSet>

      <Separator />

      <section className="derived-facts" aria-labelledby="derived-heading">
        <h2 id="derived-heading">Derived</h2>
        <dl>
          <div><dt>Aspect ratio</dt><dd>{facts.aspectRatio}</dd></div>
          <div><dt>Horizontal stretch</dt><dd>{facts.horizontalStretch.toFixed(3)}×</dd></div>
          <div><dt>Game pixels</dt><dd>{facts.gameMegapixels.toFixed(2)} Mpx</dd></div>
          <div><dt>Rendered pixels</dt><dd>{signedPercent(facts.renderedPixelDeltaPercent)}</dd></div>
        </dl>
      </section>

      <footer className="profile-actions">
        <AlertDialog>
          <AlertDialogTrigger asChild>
            <Button variant="destructive">
              <Trash2 data-icon="inline-start" />
              Delete profile
            </Button>
          </AlertDialogTrigger>
          <AlertDialogContent>
            <AlertDialogHeader>
              <AlertDialogTitle>Delete {draft.game.name}?</AlertDialogTitle>
              <AlertDialogDescription>
                This removes the profile and its automatic display rules.
              </AlertDialogDescription>
            </AlertDialogHeader>
            <AlertDialogFooter>
              <AlertDialogCancel>Cancel</AlertDialogCancel>
              <AlertDialogAction
                variant="destructive"
                onClick={() => void onDelete(draft.id)}
              >
                Delete profile
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
        <div>
          <Button
            variant="outline"
            onClick={() =>
              void runAction("test", () => onTest(draft.id), "Profile test started.")
            }
            disabled={pendingAction !== null || !status.capabilities.snapshotRestoration}
          >
            {pendingAction === "test" ? (
              <Spinner data-icon="inline-start" />
            ) : (
              <Play data-icon="inline-start" />
            )}
            Test profile
          </Button>
          <Button
            onClick={() =>
              void runAction("apply", () => onApply(draft.id), "Profile applied.")
            }
            disabled={pendingAction !== null}
          >
            {pendingAction === "apply" ? (
              <Spinner data-icon="inline-start" />
            ) : (
              <Check data-icon="inline-start" />
            )}
            Apply profile
          </Button>
        </div>
      </footer>
    </article>
  );
}
