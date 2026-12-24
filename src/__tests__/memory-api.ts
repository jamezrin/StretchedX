import type {
  AppEventHandlers,
  AppSettings,
  AppStatus,
  Display,
  FoundGames,
  GameProfile,
  StretchedXApi,
  Program,
} from "@/lib/tauri";

const capabilities: AppStatus["capabilities"] = {
  gameResolution: true,
  outputResolution: true,
  refreshRate: true,
  scalingStretch: true,
  scalingFit: true,
  scalingFill: true,
  scalingInteger: true,
  scalingNative: true,
  physicalSwitching: true,
  snapshotRestoration: true,
  launchWrapping: false,
};

const status: AppStatus = {
  backend: { kind: "windows_native", name: "Windows native" },
  capabilities,
  automationPaused: false,
  canResumeAutomation: true,
  activeProfileIds: [],
  recovery: { state: "none" },
  startupErrors: [],
  testSecondsRemaining: null,
  shuttingDown: false,
};

export const profile: GameProfile = {
  schemaVersion: 1,
  id: "11111111-1111-4111-8111-111111111111",
  game: {
    id: "22222222-2222-4222-8222-222222222222",
    name: "Rust",
    steamAppId: 252490,
    executableMatchers: [{ executableName: "RustClient.exe" }],
    artwork: null,
  },
  targetDisplayId: "display-main",
  displaySettings: {
    gameResolution: { width: 1920, height: 1440 },
    outputResolution: { width: 2560, height: 1440 },
    refreshRateMillihertz: 240_000,
    scalingMode: "stretch",
    fullscreen: true,
  },
  automationRules: {
    applyOnProcessStart: true,
    restoreOnFinalProcessExit: true,
  },
  enabled: true,
};

export const display: Display = {
  id: "display-main",
  name: "Gigabyte FO27Q2",
  nativeResolution: { width: 2560, height: 1440 },
  currentMode: {
    resolution: { width: 2560, height: 1440 },
    refreshRateMillihertz: 240_000,
  },
  availableModes: [
    {
      resolution: { width: 2560, height: 1440 },
      refreshRateMillihertz: 240_000,
    },
    {
      resolution: { width: 1920, height: 1440 },
      refreshRateMillihertz: 144_000,
    },
    {
      resolution: { width: 1920, height: 1080 },
      refreshRateMillihertz: 60_000,
    },
  ],
  primary: true,
};

const settings: AppSettings = {
  schemaVersion: 1,
  startWithOs: false,
  closeToTray: true,
  watcherPollIntervalMs: 500,
};

/** A Windows machine that remembers what the app asked it to do. */
export class MemoryApi implements StretchedXApi {
  status = structuredClone(status);
  profiles = [structuredClone(profile)];
  displays = [structuredClone(display)];
  settings = structuredClone(settings);
  found: FoundGames = {
    running: [],
    steam: [
      {
        appId: 730,
        name: "Counter-Strike 2",
        installDir: "D:\\Steam\\steamapps\\common\\Counter-Strike 2",
        manifestPath: "D:\\Steam\\steamapps\\appmanifest_730.acf",
      },
    ],
    errors: [],
  };
  findCalls = 0;
  /** What the user picks in the system's file picker. */
  picked: Program | null = null;
  pickError: unknown = null;
  pickFolders: Array<string | null> = [];
  handlers: AppEventHandlers | null = null;
  calls: string[] = [];
  saveCalls: GameProfile[] = [];
  applyCalls: string[] = [];
  testCalls: string[] = [];
  pauseCalls: boolean[] = [];
  pauseError: unknown = null;
  getStatusCalls = 0;
  listDisplayCalls = 0;
  saveError: unknown = null;
  deleteError: unknown = null;
  revertError: unknown = null;
  testError: unknown = null;
  testResult: Promise<void> | null = null;
  listenError: unknown = null;

  async getStatus() {
    this.getStatusCalls += 1;
    return structuredClone(this.status);
  }
  async listProfiles() {
    return structuredClone(this.profiles);
  }
  async listDisplays() {
    this.listDisplayCalls += 1;
    return structuredClone(this.displays);
  }
  async getSettings() {
    return structuredClone(this.settings);
  }
  async saveProfile(next: GameProfile) {
    this.calls.push("save");
    this.saveCalls.push(structuredClone(next));
    if (this.saveError) throw this.saveError;
    this.profiles = this.profiles.map((item) =>
      item.id === next.id ? structuredClone(next) : item,
    );
  }
  async deleteProfile(profileId: string) {
    if (this.deleteError) throw this.deleteError;
    this.profiles = this.profiles.filter((item) => item.id !== profileId);
  }
  async applyProfile(profileId: string) {
    this.calls.push("apply");
    this.applyCalls.push(profileId);
  }
  async restoreDesktop() {}
  async testProfile(profileId: string) {
    this.testCalls.push(profileId);
    if (this.testResult) await this.testResult;
    if (this.testError) throw this.testError;
    this.status = {
      ...this.status,
      activeProfileIds: [profileId],
      testSecondsRemaining: 15,
    };
    this.handlers?.onTestCountdown({
      profileId,
      secondsRemaining: 15,
    });
  }
  async keepTest() {
    this.status = { ...this.status, testSecondsRemaining: null };
    this.handlers?.onStatus(structuredClone(this.status));
  }
  async revertTest() {
    if (this.revertError) throw this.revertError;
    this.status = {
      ...this.status,
      activeProfileIds: [],
      testSecondsRemaining: null,
    };
    this.handlers?.onStatus(structuredClone(this.status));
  }
  async findGames() {
    this.findCalls += 1;
    return structuredClone(this.found);
  }
  async chooseProgram(startFolder: string | null) {
    this.pickFolders.push(startFolder);
    if (this.pickError) throw this.pickError;
    return structuredClone(this.picked);
  }
  async gamescopeLaunchOptions() {
    return "gamescope -w 1920 -h 1440 -- %command%";
  }
  async launchSteamGame() {}
  async setAutomationPaused(paused: boolean) {
    this.pauseCalls.push(paused);
    if (this.pauseError) throw this.pauseError;
    this.status = { ...this.status, automationPaused: paused };
    this.handlers?.onStatus(structuredClone(this.status));
  }
  async saveSettings(next: AppSettings) {
    this.settings = structuredClone(next);
  }
  async listen(handlers: AppEventHandlers) {
    if (this.listenError) throw this.listenError;
    this.handlers = handlers;
    return () => {
      this.handlers = null;
    };
  }
}
