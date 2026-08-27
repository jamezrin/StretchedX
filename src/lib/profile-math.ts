export type Resolution = {
  width: number;
  height: number;
};

export type ScalingMode = "stretch" | "fit" | "fill" | "integer" | "native";

export type EditableDisplaySettings = {
  gameResolution: Resolution;
  outputResolution: Resolution;
  refreshRateMillihertz: number | null;
  scalingMode: ScalingMode;
  fullscreen: boolean;
};

export type ProfilePreset =
  | "native"
  | "stretch-4-3"
  | "performance-4-3"
  | "custom";

type ResolutionFactsInput = {
  game: readonly [number, number];
  output: readonly [number, number];
};

export type ResolutionFacts = {
  aspectRatio: string;
  horizontalStretch: number;
  gameMegapixels: number;
  outputMegapixels: number;
  renderedPixelDeltaPercent: number;
};

const roundTo = (value: number, places: number) => {
  const factor = 10 ** places;
  return Math.round((value + Number.EPSILON) * factor) / factor;
};

const greatestCommonDivisor = (left: number, right: number): number => {
  let a = Math.abs(Math.trunc(left));
  let b = Math.abs(Math.trunc(right));
  while (b !== 0) {
    const remainder = a % b;
    a = b;
    b = remainder;
  }
  return a || 1;
};

export function deriveResolutionFacts({
  game,
  output,
}: ResolutionFactsInput): ResolutionFacts {
  const [gameWidth, gameHeight] = game;
  const [outputWidth, outputHeight] = output;
  const divisor = greatestCommonDivisor(gameWidth, gameHeight);
  const gamePixels = gameWidth * gameHeight;
  const outputPixels = outputWidth * outputHeight;
  const gameAspect = gameWidth / gameHeight;
  const outputAspect = outputWidth / outputHeight;

  return {
    aspectRatio: `${gameWidth / divisor}:${gameHeight / divisor}`,
    horizontalStretch: roundTo(outputAspect / gameAspect, 3),
    gameMegapixels: roundTo(gamePixels / 1_000_000, 2),
    outputMegapixels: roundTo(outputPixels / 1_000_000, 2),
    renderedPixelDeltaPercent: roundTo((gamePixels / outputPixels - 1) * 100, 1),
  };
}

const sameResolution = (left: Resolution, right: Resolution) =>
  left.width === right.width && left.height === right.height;

export function applyProfilePreset(
  preset: ProfilePreset,
  current: EditableDisplaySettings,
  nativeResolution: Resolution,
): EditableDisplaySettings {
  if (preset === "custom") return current;
  if (preset === "native") {
    return {
      ...current,
      gameResolution: { ...nativeResolution },
      outputResolution: { ...nativeResolution },
      scalingMode: "native",
    };
  }

  return {
    ...current,
    gameResolution:
      preset === "stretch-4-3"
        ? { width: 1920, height: 1440 }
        : { width: 1280, height: 960 },
    outputResolution: { ...nativeResolution },
    scalingMode: "stretch",
  };
}

export function deriveProfilePreset(
  settings: EditableDisplaySettings,
  nativeResolution: Resolution,
): ProfilePreset {
  if (
    settings.scalingMode === "native" &&
    sameResolution(settings.gameResolution, nativeResolution) &&
    sameResolution(settings.outputResolution, nativeResolution)
  ) {
    return "native";
  }
  if (
    settings.scalingMode === "stretch" &&
    sameResolution(settings.outputResolution, nativeResolution)
  ) {
    if (
      settings.gameResolution.width === 1920 &&
      settings.gameResolution.height === 1440
    ) {
      return "stretch-4-3";
    }
    if (
      settings.gameResolution.width === 1280 &&
      settings.gameResolution.height === 960
    ) {
      return "performance-4-3";
    }
  }
  return "custom";
}
