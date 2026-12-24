import { defaultDisplay } from "@/lib/displays";
import type { EditableDisplaySettings, ScalingMode } from "@/lib/profile-math";
import {
  applyShape, availableShapes, withSupportedRefresh, type AspectShape, type ProfileShape, type Screen,
} from "@/lib/shapes";
import type { AppError, AppStatus, Display, GameProfile } from "@/lib/tauri";

export type NewGame = {
  name: string;
  steamAppId: number | null;
  programs: string[];
  shape: ProfileShape;
  applyOnStart: boolean;
  restoreOnExit: boolean;
};

const scalingPreference = [
  ["native", "scalingNative"],
  ["stretch", "scalingStretch"],
  ["fit", "scalingFit"],
  ["fill", "scalingFill"],
  ["integer", "scalingInteger"],
] as const satisfies ReadonlyArray<readonly [ScalingMode, keyof AppStatus["capabilities"]]>;
const preferredScaling = ({ capabilities }: AppStatus): ScalingMode | null =>
  scalingPreference.find(([, capability]) => capabilities[capability])?.[0] ?? null;

const newId = () => typeof crypto.randomUUID === "function"
  ? crypto.randomUUID()
  : `00000000-0000-4000-8000-${String(Date.now()).slice(-12).padStart(12, "0")}`;

/** Why no game can be added right now, or null when one can. */
export function newGameProblem(status: AppStatus, displays: Display[]): AppError | null {
  if (preferredScaling(status) === null) return {
    category: "unsupported", code: "unsupported_scaling_mode",
    message: "No supported scaling mode is available.", platformCode: null,
  };
  if (status.capabilities.physicalSwitching && displays.length === 0) return {
    category: "validation", code: "display_required",
    message: "Connect a monitor before adding a game.", platformCode: null,
  };
  return null;
}

/** The main monitor, or a common one when it could not be detected. */
function newGameScreen(status: AppStatus, displays: Display[]): Screen {
  const display = defaultDisplay(displays);
  return {
    native: display?.nativeResolution ?? { width: 1920, height: 1080 },
    modes: display?.availableModes ?? [],
    anyGameSize: status.capabilities.launchWrapping,
  };
}

export function newGameShapes(status: AppStatus, displays: Display[]): AspectShape[] {
  const { gameResolution, outputResolution, scalingStretch, scalingFit } = status.capabilities;
  return gameResolution && outputResolution && (scalingStretch || scalingFit)
    ? availableShapes(newGameScreen(status, displays)) : [];
}

export function newGameProfile(
  game: NewGame, status: AppStatus, displays: Display[],
): GameProfile {
  const scalingMode = preferredScaling(status);
  if (scalingMode === null) throw newGameProblem(status, displays);
  const display = defaultDisplay(displays);
  const screen = newGameScreen(status, displays);
  const atNativeSize: EditableDisplaySettings = withSupportedRefresh({
    gameResolution: { ...screen.native },
    outputResolution: { ...screen.native },
    refreshRateMillihertz: display?.currentMode.refreshRateMillihertz ?? null,
    scalingMode,
    fullscreen: true,
  }, screen.modes);
  const watched = status.capabilities.physicalSwitching;
  return {
    schemaVersion: 1,
    id: newId(),
    game: {
      id: newId(),
      name: game.name.trim(),
      steamAppId: game.steamAppId,
      executableMatchers: game.programs.map((executableName) => ({ executableName })),
      artwork: null,
    },
    targetDisplayId: display?.id ?? "",
    displaySettings: applyShape(game.shape, atNativeSize, screen, status.capabilities),
    automationRules: {
      applyOnProcessStart: watched && game.applyOnStart,
      restoreOnFinalProcessExit: watched && game.restoreOnExit,
    },
    enabled: watched && game.programs.length > 0,
  };
}
