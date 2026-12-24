import type { Resolution } from "@/lib/profile-math";
import type { AppStatus, Display } from "@/lib/tauri";

/** Choices for launch-only profiles when the monitor could not be detected. */
export const commonResolutions: Resolution[] = [
  [1280, 720], [1280, 800], [1600, 900], [1680, 1050], [1920, 1080], [1920, 1200], [2560, 1080],
  [2560, 1440], [2560, 1600], [3440, 1440], [3840, 1600], [3840, 2160], [5120, 1440],
].map(([width, height]) => ({ width, height }));
export const commonRefreshRates = [60, 75, 120, 144, 165, 180, 240, 360].map((rate) => rate * 1000);

export const defaultDisplay = (displays: Display[]): Display | undefined =>
  displays.find((display) => display.primary) ?? displays[0];

/** Whether Stretched X watches for games itself, rather than only preparing launch options. */
export const runsInBackground = ({ capabilities }: AppStatus) =>
  capabilities.physicalSwitching && capabilities.snapshotRestoration;
