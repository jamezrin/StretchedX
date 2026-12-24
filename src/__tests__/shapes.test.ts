import { describe, expect, it } from "vitest";

import type { EditableDisplaySettings, Resolution } from "@/lib/profile-math";
import {
  applyShape, availableShapes, deriveShape, moveToScreen, shapeResolution, type Screen,
} from "@/lib/shapes";
import type { BackendCapabilities, DisplayMode } from "@/lib/tauri";

const size = (text: string): Resolution => {
  const [width, height] = text.split("x").map(Number);
  return { width, height };
};
const modes = (list: string, hertz = 60): DisplayMode[] =>
  list.split(" ").map((text) => ({ resolution: size(text), refreshRateMillihertz: hertz * 1000 }));

/** A monitor Windows switches, limited to the modes its driver lists. */
const monitor = (native: string, list: string): Screen => ({
  native: size(native), modes: modes(`${list} ${native}`), anyGameSize: false,
});
/** Gamescope can draw a game at any size, so only the native size matters. */
const wrapped = (native: string): Screen => ({
  native: size(native), modes: [], anyGameSize: true,
});

const small = "800x600 1024x768 1152x864 1280x720 1280x768 1280x800 1280x960 1280x1024 1360x768 1366x768 1600x900 1680x1050";
const fullHd = monitor("1920x1080", small);
const quadHd = monitor("2560x1440", `${small} 1920x1080 1920x1200 1920x1440 1600x1200`);
const ultraHd = monitor("3840x2160", `${small} 1920x1080 1920x1200 1920x1440 1600x1200 2560x1440 2560x1600 2048x1536`);
const ultrawide = monitor("3440x1440", `${small} 1920x1080 1920x1200 1920x1440 1600x1200 2560x1080 2560x1440`);
const laptop = monitor("2560x1600", `${small} 1920x1080 1920x1200 1920x1440 1600x1200 2560x1440`);

const capabilities: BackendCapabilities = {
  gameResolution: true, outputResolution: true, refreshRate: true,
  scalingStretch: true, scalingFit: true, scalingFill: false,
  scalingInteger: false, scalingNative: true,
  physicalSwitching: true, snapshotRestoration: true, launchWrapping: false,
};
const nativeSettings = (native: string, hertz: number | null = 60): EditableDisplaySettings => ({
  gameResolution: size(native), outputResolution: size(native),
  refreshRateMillihertz: hertz === null ? null : hertz * 1000,
  scalingMode: "native", fullscreen: true,
});
const offered = (screen: Screen) => Object.fromEntries(availableShapes(screen).map((shape) => {
  const { width, height } = shapeResolution(shape, screen)!;
  return [shape, `${width}x${height}`];
}));

describe("shapes on a monitor with fixed modes", () => {
  it.each([
    ["1080p", fullHd, { "16:10": "1680x1050", "4:3": "1280x960", "5:4": "1280x1024" }],
    ["1440p", quadHd, { "16:10": "1920x1200", "4:3": "1920x1440", "5:4": "1280x1024" }],
    ["4K", ultraHd, { "16:10": "2560x1600", "4:3": "2048x1536", "5:4": "1280x1024" }],
    ["ultrawide", ultrawide, {
      "16:9": "2560x1440", "16:10": "1920x1200", "4:3": "1920x1440", "5:4": "1280x1024",
    }],
    ["16:10", laptop, { "4:3": "1920x1440", "5:4": "1280x1024" }],
  ])("offers the largest real mode of each narrower shape at %s", (_name, screen, expected) => {
    expect(offered(screen)).toEqual(expected);
  });

  it("leaves out a shape the monitor has no mode for", () => {
    expect(availableShapes(monitor("1920x1080", "1280x720 1680x1050"))).toEqual(["16:10"]);
  });

  it("never offers a virtual mode larger than the monitor", () => {
    const superSampled = monitor("1920x1080", "1280x960 2880x2160");

    expect(shapeResolution("4:3", superSampled)).toEqual(size("1280x960"));
  });
});

describe("shapes in a launch wrapper", () => {
  it.each([
    ["1080p", "1920x1080", { "16:10": "1728x1080", "4:3": "1440x1080", "5:4": "1350x1080" }],
    ["1440p", "2560x1440", { "16:10": "2304x1440", "4:3": "1920x1440", "5:4": "1800x1440" }],
    ["4K", "3840x2160", { "16:10": "3456x2160", "4:3": "2880x2160", "5:4": "2700x2160" }],
    ["ultrawide", "3440x1440", {
      "16:9": "2560x1440", "16:10": "2304x1440", "4:3": "1920x1440", "5:4": "1800x1440",
    }],
    ["16:10", "2560x1600", { "4:3": "2134x1600", "5:4": "2000x1600" }],
  ])("fills the monitor's height at %s", (_name, native, expected) => {
    expect(offered(wrapped(native))).toEqual(expected);
  });
});

describe("choosing a shape", () => {
  it.each([
    ["1080p", fullHd], ["1440p", quadHd], ["4K", ultraHd],
    ["ultrawide", ultrawide], ["16:10", laptop], ["wrapped 1080p", wrapped("1920x1080")],
  ])("stays selected after it is applied at %s", (_name, screen) => {
    const native = `${screen.native.width}x${screen.native.height}`;
    expect(availableShapes(screen).length).toBeGreaterThan(0);
    for (const shape of availableShapes(screen)) {
      const applied = applyShape(shape, nativeSettings(native), screen, capabilities);

      expect(applied.outputResolution).toEqual(screen.native);
      expect(deriveShape(applied, screen)).toBe(shape);
    }
  });

  it("stretches when coming from native, because native scaling cannot change the shape", () => {
    const applied = applyShape("4:3", nativeSettings("2560x1440"), quadHd, capabilities);

    expect(applied.scalingMode).toBe("stretch");
  });

  it("fits when stretching is not supported", () => {
    const applied = applyShape("4:3", nativeSettings("2560x1440"), quadHd, {
      ...capabilities, scalingStretch: false,
    });

    expect(applied.scalingMode).toBe("fit");
  });

  it("keeps the scaling the user already chose", () => {
    const settings = { ...nativeSettings("2560x1440"), scalingMode: "fit" as const };

    expect(applyShape("4:3", settings, quadHd, capabilities).scalingMode).toBe("fit");
  });

  it("goes back to the monitor's own size and scaling", () => {
    const stretched = applyShape("4:3", nativeSettings("2560x1440"), quadHd, capabilities);

    const native = applyShape("native", stretched, quadHd, capabilities);

    expect(native).toEqual(nativeSettings("2560x1440"));
    expect(deriveShape(native, quadHd)).toBe("native");
  });

  it("drops a refresh rate the monitor cannot use at its native size", () => {
    const settings = nativeSettings("1920x1080", 240);

    expect(applyShape("4:3", settings, quadHd, capabilities).refreshRateMillihertz).toBeNull();
  });

  it("keeps the refresh rate when the monitor's modes are unknown", () => {
    const settings = nativeSettings("1920x1080", 240);

    expect(applyShape("4:3", settings, wrapped("1920x1080"), capabilities).refreshRateMillihertz)
      .toBe(240_000);
  });

  it("changes nothing when the shape is not available", () => {
    const settings = nativeSettings("1920x1080");

    expect(applyShape("16:9", settings, fullHd, capabilities)).toBe(settings);
    expect(applyShape("custom", settings, fullHd, capabilities)).toBe(settings);
  });

  it("calls any other combination custom", () => {
    const settings = { ...nativeSettings("2560x1440"), gameResolution: size("1600x1200") };

    expect(deriveShape(settings, quadHd)).toBe("custom");
  });
});

describe("moving a profile to another monitor", () => {
  it("keeps the shape at the new monitor's size", () => {
    const settings = applyShape("4:3", nativeSettings("2560x1440"), quadHd, capabilities);

    const moved = moveToScreen("4:3", settings, fullHd, capabilities);

    expect(moved).toMatchObject({
      gameResolution: size("1280x960"), outputResolution: size("1920x1080"), scalingMode: "stretch",
    });
  });

  it("uses the native size when the new monitor cannot show the shape", () => {
    const settings = applyShape("16:9", nativeSettings("3440x1440"), ultrawide, capabilities);

    const moved = moveToScreen("16:9", settings, fullHd, capabilities);

    expect(deriveShape(moved, fullHd)).toBe("native");
  });

  it("keeps the parts of a custom profile the new monitor supports", () => {
    const settings = {
      ...nativeSettings("2560x1440", 240), gameResolution: size("1280x960"),
      scalingMode: "stretch" as const,
    };

    expect(moveToScreen("custom", settings, fullHd, capabilities)).toMatchObject({
      gameResolution: size("1280x960"), outputResolution: size("1920x1080"),
      refreshRateMillihertz: null, scalingMode: "stretch",
    });
  });

  it("keeps any custom game size in a launch wrapper", () => {
    const settings = { ...nativeSettings("2560x1440"), gameResolution: size("1111x999") };

    expect(moveToScreen("custom", settings, { ...fullHd, anyGameSize: true }, capabilities)
      .gameResolution).toEqual(size("1111x999"));
  });
});
