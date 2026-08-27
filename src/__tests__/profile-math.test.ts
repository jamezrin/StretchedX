import { describe, expect, it } from "vitest";

import {
  applyProfilePreset,
  deriveProfilePreset,
  deriveResolutionFacts,
  type EditableDisplaySettings,
} from "@/lib/profile-math";

const customSettings: EditableDisplaySettings = {
  gameResolution: { width: 1600, height: 1200 },
  outputResolution: { width: 2560, height: 1440 },
  refreshRateMillihertz: 240_000,
  scalingMode: "stretch",
  fullscreen: true,
};

describe("deriveResolutionFacts", () => {
  it("reports a 4:3 game stretched to widescreen with 25% fewer rendered pixels", () => {
    expect(
      deriveResolutionFacts({
        game: [1920, 1440],
        output: [2560, 1440],
      }),
    ).toMatchObject({
      aspectRatio: "4:3",
      horizontalStretch: 1.333,
      gameMegapixels: 2.76,
      outputMegapixels: 3.69,
      renderedPixelDeltaPercent: -25,
    });
  });

  it("reduces uncommon aspect ratios using integer factors", () => {
    expect(
      deriveResolutionFacts({ game: [3440, 1440], output: [3440, 1440] }),
    ).toMatchObject({ aspectRatio: "43:18", horizontalStretch: 1 });
  });
});

describe("profile presets", () => {
  it("applies the performance 4:3 preset against the selected display native mode", () => {
    expect(
      applyProfilePreset("performance-4-3", customSettings, {
        width: 2560,
        height: 1440,
      }),
    ).toMatchObject({
      gameResolution: { width: 1280, height: 960 },
      outputResolution: { width: 2560, height: 1440 },
      scalingMode: "stretch",
    });
  });

  it("derives Custom when a preset-owned value is edited", () => {
    const preset = applyProfilePreset("stretch-4-3", customSettings, {
      width: 2560,
      height: 1440,
    });

    expect(deriveProfilePreset(preset, { width: 2560, height: 1440 })).toBe(
      "stretch-4-3",
    );
    expect(
      deriveProfilePreset(
        {
          ...preset,
          gameResolution: { width: 1600, height: 1200 },
        },
        { width: 2560, height: 1440 },
      ),
    ).toBe("custom");
  });
});
