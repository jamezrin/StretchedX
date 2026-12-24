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

export const sameResolution = (left: Resolution, right: Resolution) =>
  left.width === right.width && left.height === right.height;
