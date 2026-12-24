import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type {
  EditableDisplaySettings,
  Resolution,
  ScalingMode,
} from "@/lib/profile-math";

export type { Resolution, ScalingMode };

export type BackendCapabilities = {
  gameResolution: boolean;
  outputResolution: boolean;
  refreshRate: boolean;
  scalingStretch: boolean;
  scalingFit: boolean;
  scalingFill: boolean;
  scalingInteger: boolean;
  scalingNative: boolean;
  physicalSwitching: boolean;
  snapshotRestoration: boolean;
  launchWrapping: boolean;
};

export type AppError = {
  category:
    | "validation"
    | "unsupported"
    | "storage"
    | "backend"
    | "recovery"
    | "internal";
  code: string;
  message: string;
  platformCode: number | null;
};

export type RecoveryState =
  | { state: "none" }
  | { state: "pending"; summary: string }
  | { state: "active"; summary: string }
  | { state: "failed"; error: AppError };

export type AppStatus = {
  backend: {
    kind: "windows_native" | "gamescope" | "unsupported" | "test";
    name: string;
  };
  capabilities: BackendCapabilities;
  automationPaused: boolean;
  canResumeAutomation: boolean;
  activeProfileIds: string[];
  recovery: RecoveryState;
  startupErrors: AppError[];
  testSecondsRemaining: number | null;
  shuttingDown: boolean;
};

export type ExecutableMatcher = {
  executableName: string;
};

export type GameProfile = {
  schemaVersion: 1;
  id: string;
  game: {
    id: string;
    name: string;
    steamAppId: number | null;
    executableMatchers: ExecutableMatcher[];
    artwork: string | null;
  };
  targetDisplayId: string;
  displaySettings: EditableDisplaySettings;
  automationRules: {
    applyOnProcessStart: boolean;
    restoreOnFinalProcessExit: boolean;
  };
  enabled: boolean;
};

export type DisplayMode = {
  resolution: Resolution;
  refreshRateMillihertz: number;
};

export type Display = {
  id: string;
  name: string;
  /** The panel's own resolution, whatever the desktop is set to right now. */
  nativeResolution: Resolution;
  currentMode: DisplayMode;
  availableModes: DisplayMode[];
  primary: boolean;
};

export type SteamGame = {
  appId: number;
  name: string;
  installDir: string;
  manifestPath: string;
};

/** A program a profile can watch for. */
export type Program = {
  name: string;
  executableName: string;
  /** A PNG data URI. */
  icon: string | null;
  steamAppId: number | null;
};

export type FoundGames = {
  /** Programs with a window open, starting with the one used last. */
  running: Program[];
  steam: SteamGame[];
  errors: AppError[];
};

export type AppSettings = {
  schemaVersion: 1;
  startWithOs: boolean;
  closeToTray: boolean;
  watcherPollIntervalMs: number;
};

export type TestCountdownPayload = {
  profileId: string;
  secondsRemaining: number;
};

export type AutomationEventPayload =
  | { type: "applied"; profileId: string; processIds: number[] }
  | { type: "restored"; profileId: string }
  | { type: "apply_failed"; profileId: string; error: AppError }
  | { type: "critical"; profileId: string | null; error: AppError };

export type AppEventHandlers = {
  onStatus: (status: AppStatus) => void;
  onAutomation: (event: AutomationEventPayload) => void;
  onTestCountdown: (payload: TestCountdownPayload) => void;
  onCritical: (error: AppError) => void;
};

export interface StretchedXApi {
  getStatus(): Promise<AppStatus>;
  listProfiles(): Promise<GameProfile[]>;
  listDisplays(): Promise<Display[]>;
  getSettings(): Promise<AppSettings>;
  saveProfile(profile: GameProfile): Promise<void>;
  deleteProfile(profileId: string): Promise<void>;
  applyProfile(profileId: string): Promise<void>;
  restoreDesktop(): Promise<void>;
  setAutomationPaused(paused: boolean): Promise<void>;
  testProfile(profileId: string): Promise<void>;
  keepTest(): Promise<void>;
  revertTest(): Promise<void>;
  findGames(): Promise<FoundGames>;
  /** Opens the system's file picker. Resolves to null when the user changes their mind. */
  chooseProgram(startFolder: string | null): Promise<Program | null>;
  gamescopeLaunchOptions(settings: EditableDisplaySettings): Promise<string>;
  launchSteamGame(appId: number): Promise<void>;
  saveSettings(settings: AppSettings): Promise<void>;
  listen(handlers: AppEventHandlers): Promise<UnlistenFn>;
}

export async function settleEventListeners(
  registrations: Array<Promise<UnlistenFn>>,
): Promise<UnlistenFn> {
  const results = await Promise.allSettled(registrations);
  const unlisteners = results.flatMap((registration) =>
    registration.status === "fulfilled" ? [registration.value] : [],
  );
  const failed = results.find(
    (registration): registration is PromiseRejectedResult => registration.status === "rejected",
  );
  if (failed) {
    unlisteners.forEach((unlistenEvent) => unlistenEvent());
    throw normalizeAppError(failed.reason);
  }
  return () => unlisteners.forEach((unlistenEvent) => unlistenEvent());
}

class TauriStretchedXApi implements StretchedXApi {
  getStatus = () => invoke<AppStatus>("get_status");
  listProfiles = () => invoke<GameProfile[]>("list_profiles");
  listDisplays = () => invoke<Display[]>("list_displays");
  getSettings = () => invoke<AppSettings>("get_settings");
  saveProfile = (profile: GameProfile) =>
    invoke<void>("save_profile", { profile });
  deleteProfile = (profileId: string) =>
    invoke<void>("delete_profile", { profileId });
  applyProfile = (profileId: string) =>
    invoke<void>("apply_profile", { profileId });
  restoreDesktop = () => invoke<void>("restore_desktop");
  setAutomationPaused = (paused: boolean) =>
    invoke<void>("set_automation_paused", { paused });
  testProfile = (profileId: string) =>
    invoke<void>("test_profile", { profileId });
  keepTest = () => invoke<void>("keep_test");
  revertTest = () => invoke<void>("revert_test");
  findGames = () => invoke<FoundGames>("find_games");
  chooseProgram = (startFolder: string | null) =>
    invoke<Program | null>("choose_program", { startFolder });
  gamescopeLaunchOptions = (settings: EditableDisplaySettings) =>
    invoke<string>("gamescope_launch_options", { settings });
  launchSteamGame = (appId: number) =>
    invoke<void>("launch_steam_game", { appId });
  saveSettings = (settings: AppSettings) =>
    invoke<void>("save_settings", { settings });

  async listen(handlers: AppEventHandlers): Promise<UnlistenFn> {
    return settleEventListeners([
      listen<AppStatus>("app-status", ({ payload }) => handlers.onStatus(payload)),
      listen<AutomationEventPayload>("automation-event", ({ payload }) =>
        handlers.onAutomation(payload),
      ),
      listen<TestCountdownPayload>("test-countdown", ({ payload }) =>
        handlers.onTestCountdown(payload),
      ),
      listen<AppError>("critical-error", ({ payload }) =>
        handlers.onCritical(payload),
      ),
    ]);
  }
}

const previewCapabilities: BackendCapabilities = {
  gameResolution: true,
  outputResolution: true,
  refreshRate: true,
  scalingStretch: true,
  scalingFit: true,
  scalingFill: true,
  scalingInteger: true,
  scalingNative: true,
  physicalSwitching: false,
  snapshotRestoration: false,
  launchWrapping: true,
};

const previewGames = [
  { name: "Rust", executable: "RustClient.exe", appId: 252490 },
  { name: "Counter-Strike 2", executable: "cs2.exe", appId: 730 },
  { name: "Apex Legends", executable: "r5apex.exe", appId: 1172470 },
] as const;

const createPreviewProfile = (
  game: (typeof previewGames)[number],
  index: number,
): GameProfile => ({
  schemaVersion: 1,
  id: `00000000-0000-4000-8000-${String(index + 1).padStart(12, "0")}`,
  game: {
    id: `10000000-0000-4000-8000-${String(index + 1).padStart(12, "0")}`,
    name: game.name,
    steamAppId: game.appId,
    executableMatchers: [],
    artwork: null,
  },
  targetDisplayId: "",
  displaySettings: {
    gameResolution: { width: 1920, height: 1440 },
    outputResolution: { width: 2560, height: 1440 },
    refreshRateMillihertz: 144_000,
    scalingMode: "stretch",
    fullscreen: true,
  },
  automationRules: {
    applyOnProcessStart: false,
    restoreOnFinalProcessExit: false,
  },
  enabled: false,
});

class WebPreviewStretchedXApi implements StretchedXApi {
  private profiles = previewGames.map(createPreviewProfile);
  private settings: AppSettings = {
    schemaVersion: 1,
    startWithOs: false,
    closeToTray: true,
    watcherPollIntervalMs: 500,
  };
  private status: AppStatus = {
    backend: { kind: "gamescope", name: "Gamescope" },
    capabilities: previewCapabilities,
    automationPaused: false,
    canResumeAutomation: true,
    activeProfileIds: [],
    recovery: { state: "none" },
    startupErrors: [],
    testSecondsRemaining: null,
    shuttingDown: false,
  };
  private handlers: AppEventHandlers | null = null;

  async getStatus() {
    return structuredClone(this.status);
  }
  async listProfiles() {
    return structuredClone(this.profiles);
  }
  async listDisplays(): Promise<Display[]> {
    throw {
      category: "unsupported",
      code: "unsupported_display_enumeration",
      message: "Your monitors could not be detected.",
      platformCode: null,
    } satisfies AppError;
  }
  async getSettings() {
    return structuredClone(this.settings);
  }
  async saveProfile(profile: GameProfile) {
    const index = this.profiles.findIndex((item) => item.id === profile.id);
    if (index >= 0) this.profiles[index] = structuredClone(profile);
    else this.profiles.push(structuredClone(profile));
  }
  async deleteProfile(profileId: string) {
    this.profiles = this.profiles.filter((profile) => profile.id !== profileId);
  }
  async applyProfile(profileId: string) {
    this.status = {
      ...this.status,
      activeProfileIds: [profileId],
      recovery: { state: "active", summary: "Preview desktop snapshot" },
    };
    this.handlers?.onStatus(structuredClone(this.status));
  }
  async restoreDesktop() {
    this.status = {
      ...this.status,
      activeProfileIds: [],
      recovery: { state: "none" },
      testSecondsRemaining: null,
    };
    this.handlers?.onStatus(structuredClone(this.status));
  }
  async setAutomationPaused(paused: boolean) {
    this.status = { ...this.status, automationPaused: paused };
    this.handlers?.onStatus(structuredClone(this.status));
  }
  async testProfile(profileId: string) {
    this.status = {
      ...this.status,
      activeProfileIds: [profileId],
      testSecondsRemaining: 15,
    };
    this.handlers?.onTestCountdown({ profileId, secondsRemaining: 15 });
  }
  async keepTest() {
    this.status = { ...this.status, testSecondsRemaining: null };
    this.handlers?.onStatus(structuredClone(this.status));
  }
  async revertTest() {
    await this.restoreDesktop();
  }
  async findGames() {
    return {
      running: [
        { name: "Diablo IV", executableName: "Diablo IV.exe", icon: null, steamAppId: null },
        { name: "Discord", executableName: "Discord.exe", icon: null, steamAppId: null },
      ],
      steam: [
        {
          appId: 730,
          name: "Counter-Strike 2",
          installDir: "/preview/steam/Counter-Strike 2",
          manifestPath: "/preview/steam/appmanifest_730.acf",
        },
        {
          appId: 1172470,
          name: "Apex Legends",
          installDir: "/preview/steam/Apex Legends",
          manifestPath: "/preview/steam/appmanifest_1172470.acf",
        },
        {
          appId: 1145360,
          name: "Hades",
          installDir: "/preview/steam/Hades",
          manifestPath: "/preview/steam/appmanifest_1145360.acf",
        },
      ],
      errors: [],
    };
  }
  async chooseProgram() {
    return { name: "My game", executableName: "MyGame.exe", icon: null, steamAppId: null };
  }
  async gamescopeLaunchOptions(settings: EditableDisplaySettings) {
    const game = settings.gameResolution;
    const output = settings.outputResolution;
    const refresh = settings.refreshRateMillihertz === null
      ? ""
      : ` -r ${Math.round(settings.refreshRateMillihertz / 1000)}`;
    const scaler = settings.scalingMode === "native" ? "auto" : settings.scalingMode;
    const fullscreen = settings.fullscreen ? " -f" : "";
    return `gamescope -w ${game.width} -h ${game.height} -W ${output.width} -H ${output.height}${refresh} -S ${scaler}${fullscreen} -- %command%`;
  }
  async launchSteamGame() {}
  async saveSettings(settings: AppSettings) {
    this.settings = structuredClone(settings);
  }
  async listen(handlers: AppEventHandlers) {
    this.handlers = handlers;
    return () => {
      this.handlers = null;
    };
  }
}

const isTauriRuntime = () =>
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

let api: StretchedXApi | undefined;

export function getStretchedXApi(): StretchedXApi {
  api ??= isTauriRuntime()
    ? new TauriStretchedXApi()
    : new WebPreviewStretchedXApi();
  return api;
}

export function normalizeAppError(error: unknown): AppError {
  if (
    typeof error === "object" &&
    error !== null &&
    "code" in error &&
    "message" in error
  ) {
    const candidate = error as Partial<AppError>;
    return {
      category: candidate.category ?? "internal",
      code: String(candidate.code),
      message: String(candidate.message),
      platformCode: candidate.platformCode ?? null,
    };
  }
  return {
    category: "internal",
    code: "unexpected_error",
    message: error instanceof Error ? error.message : String(error),
    platformCode: null,
  };
}
