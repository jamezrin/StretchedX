import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { App } from "@/App";
import type {
  AppEventHandlers,
  AppSettings,
  AppStatus,
  Display,
  GameProfile,
  GameResXApi,
  SteamGame,
} from "@/lib/tauri";

const profileId = "11111111-1111-4111-8111-111111111111";

const gamescopeStatus: AppStatus = {
  backend: { kind: "gamescope", name: "Gamescope" },
  capabilities: {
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
  },
  automationPaused: false,
  activeProfileIds: [],
  recovery: { state: "none" },
  testSecondsRemaining: null,
  shuttingDown: false,
};

const gamescopeProfile: GameProfile = {
  schemaVersion: 1,
  id: profileId,
  game: {
    id: "22222222-2222-4222-8222-222222222222",
    name: "Rust",
    steamAppId: 252490,
    executableMatchers: [],
    artwork: null,
  },
  targetDisplayId: "",
  displaySettings: {
    gameResolution: { width: 1920, height: 1440 },
    outputResolution: { width: 2560, height: 1440 },
    refreshRateMillihertz: 240_000,
    scalingMode: "stretch",
    fullscreen: true,
  },
  automationRules: {
    applyOnProcessStart: false,
    restoreOnFinalProcessExit: false,
  },
  enabled: false,
};

const settings: AppSettings = {
  startWithOs: false,
  closeToTray: true,
  watcherPollIntervalMs: 500,
};

class GamescopeApi implements GameResXApi {
  handlers: AppEventHandlers | null = null;
  saveCalls: GameProfile[] = [];
  launchCalls = 0;
  steamLaunchCalls: number[] = [];

  async getStatus() {
    return structuredClone(gamescopeStatus);
  }
  async listProfiles() {
    return [structuredClone(gamescopeProfile)];
  }
  async listDisplays(): Promise<Display[]> {
    throw {
      category: "unsupported",
      code: "unsupported_display_enumeration",
      message: "Gamescope launch wrapping does not enumerate physical displays.",
      platformCode: null,
    };
  }
  async getSettings() {
    return structuredClone(settings);
  }
  async saveProfile(profile: GameProfile) {
    this.saveCalls.push(structuredClone(profile));
  }
  async deleteProfile() {}
  async applyProfile() {}
  async restoreDesktop() {}
  async testProfile() {}
  async keepTest() {}
  async revertTest() {}
  async discoverSteam(): Promise<SteamGame[]> {
    return [];
  }
  async gamescopeLaunchOptions() {
    this.launchCalls += 1;
    return "gamescope -w 1920 -h 1440 -W 2560 -H 1440 -r 240 -S stretch -f -- %command%";
  }
  async launchSteamGame(appId: number) {
    this.steamLaunchCalls.push(appId);
  }
  async saveSettings() {}
  async listen(handlers: AppEventHandlers) {
    this.handlers = handlers;
    return () => {
      this.handlers = null;
    };
  }
}

describe("platform-specific flows", () => {
  it("keeps successful Gamescope data when physical display enumeration is unsupported", async () => {
    render(<App api={new GamescopeApi()} />);

    expect(await screen.findByRole("heading", { name: "Rust" })).toBeInTheDocument();
    expect(screen.queryByLabelText("Loading profiles")).not.toBeInTheDocument();
    expect(
      screen.getByText("Gamescope does not enumerate physical displays."),
    ).toBeInTheDocument();
  });

  it("generates and copies exact Gamescope launch options with Steam instructions", async () => {
    const api = new GamescopeApi();
    const writeText = vi.fn().mockResolvedValue(undefined);
    const user = userEvent.setup();
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText },
    });
    render(<App api={api} />);
    await screen.findByRole("heading", { name: "Rust" });

    await user.click(screen.getByRole("button", { name: "Generate launch options" }));

    const launchOptions =
      "gamescope -w 1920 -h 1440 -W 2560 -H 1440 -r 240 -S stretch -f -- %command%";
    expect(await screen.findByText(launchOptions)).toBeInTheDocument();
    expect(screen.getByText("steam://rungameid/252490")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Copy launch options" }));
    expect(writeText).toHaveBeenCalledWith(launchOptions);
    expect(await screen.findByText("Launch options copied.")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Open in Steam" }));
    expect(api.steamLaunchCalls).toEqual([252490]);
    expect(await screen.findByText("Opening Rust in Steam.")).toBeInTheDocument();
  });
});
