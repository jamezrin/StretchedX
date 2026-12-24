import { describe, expect, it } from "vitest";

import { deriveResolutionFacts } from "@/lib/profile-math";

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
