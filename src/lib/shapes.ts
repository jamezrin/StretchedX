import { sameResolution, type EditableDisplaySettings, type Resolution, type ScalingMode } from "@/lib/profile-math";
import type { BackendCapabilities, DisplayMode } from "@/lib/tauri";

const aspectRatios = { "16:9": 16 / 9, "16:10": 16 / 10, "4:3": 4 / 3, "5:4": 5 / 4 } as const;
/** Real modes are rounded, such as 1366×768 for 16:9, so shapes match within one percent. */
const aspectTolerance = 0.01;

export type AspectShape = keyof typeof aspectRatios;
export type ProfileShape = "native" | AspectShape | "custom";

/** What a profile's monitor can show. */
export type Screen = {
  native: Resolution;
  /** Empty when the monitor could not be detected. */
  modes: DisplayMode[];
  /** Gamescope draws a game at any size. Windows can only use the monitor's own modes. */
  anyGameSize: boolean;
};

const aspectOf = ({ width, height }: Resolution) => width / height;
const pixels = ({ width, height }: Resolution) => width * height;

/** The best game resolution for a shape, or null when this monitor cannot show it. */
export function shapeResolution(shape: AspectShape, screen: Screen): Resolution | null {
  const { native } = screen;
  const aspect = aspectRatios[shape];
  if (aspect >= aspectOf(native) * (1 - aspectTolerance)) return null;
  if (screen.anyGameSize) {
    return { width: Math.round((native.height * aspect) / 2) * 2, height: native.height };
  }
  return screen.modes
    .map((mode) => mode.resolution)
    .filter((resolution) =>
      resolution.width <= native.width && resolution.height <= native.height &&
      Math.abs(aspectOf(resolution) / aspect - 1) <= aspectTolerance)
    .reduce<Resolution | null>(
      (best, resolution) => best === null || pixels(resolution) > pixels(best) ? resolution : best,
      null,
    );
}

export function availableShapes(screen: Screen): AspectShape[] {
  return (Object.keys(aspectRatios) as AspectShape[])
    .filter((shape) => shapeResolution(shape, screen) !== null);
}

export function deriveShape(settings: EditableDisplaySettings, screen: Screen): ProfileShape {
  if (!sameResolution(settings.outputResolution, screen.native)) return "custom";
  if (sameResolution(settings.gameResolution, screen.native)) return "native";
  return availableShapes(screen).find((shape) =>
    sameResolution(settings.gameResolution, shapeResolution(shape, screen)!)) ?? "custom";
}

/** Native scaling cannot change a picture's shape, so another mode has to take over from it. */
function shapedScaling(current: ScalingMode, capabilities: BackendCapabilities): ScalingMode {
  if (current !== "native") return current;
  if (capabilities.scalingStretch) return "stretch";
  return capabilities.scalingFit ? "fit" : current;
}

export function applyShape(
  shape: ProfileShape, settings: EditableDisplaySettings, screen: Screen,
  capabilities: BackendCapabilities,
): EditableDisplaySettings {
  if (shape === "custom") return settings;
  const gameResolution = shape === "native" ? screen.native : shapeResolution(shape, screen);
  if (gameResolution === null) return settings;
  return withSupportedRefresh({
    ...settings,
    gameResolution: { ...gameResolution },
    outputResolution: { ...screen.native },
    scalingMode: shape !== "native" ? shapedScaling(settings.scalingMode, capabilities)
      : capabilities.scalingNative ? "native" : settings.scalingMode,
  }, screen.modes);
}

/** Falls back to the system's rate when the monitor cannot use the chosen one at this size. */
export function withSupportedRefresh(
  settings: EditableDisplaySettings, modes: DisplayMode[],
): EditableDisplaySettings {
  const supported = modes.length === 0 || settings.refreshRateMillihertz === null ||
    modes.some((mode) => sameResolution(mode.resolution, settings.outputResolution) &&
      mode.refreshRateMillihertz === settings.refreshRateMillihertz);
  return supported ? settings : { ...settings, refreshRateMillihertz: null };
}

/** Keeps the chosen shape on another monitor, or uses that monitor's native size. */
export function moveToScreen(
  shape: ProfileShape, settings: EditableDisplaySettings, screen: Screen,
  capabilities: BackendCapabilities,
): EditableDisplaySettings {
  if (shape !== "custom") {
    const kept = shape === "native" || shapeResolution(shape, screen) !== null ? shape : "native";
    return applyShape(kept, settings, screen, capabilities);
  }
  const supported = (resolution: Resolution) =>
    screen.modes.some((mode) => sameResolution(mode.resolution, resolution))
      ? resolution : { ...screen.native };
  return withSupportedRefresh({
    ...settings,
    gameResolution: screen.anyGameSize ? settings.gameResolution : supported(settings.gameResolution),
    outputResolution: supported(settings.outputResolution),
  }, screen.modes);
}
