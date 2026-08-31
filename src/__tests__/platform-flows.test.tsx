import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

const { writeClipboardText } = vi.hoisted(() => ({
  writeClipboardText: vi.fn().mockResolvedValue(undefined),
}));
vi.mock("@tauri-apps/plugin-clipboard-manager", () => ({
  writeText: writeClipboardText,
}));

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
  canResumeAutomation: true,
  activeProfileIds: [],
  recovery: { state: "none" },
  startupErrors: [],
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
  schemaVersion: 1,
  startWithOs: false,
  closeToTray: true,
  watcherPollIntervalMs: 500,
};

class GamescopeApi implements GameResXApi {
  status = structuredClone(gamescopeStatus);
  handlers: AppEventHandlers | null = null;
  saveCalls: GameProfile[] = [];
  launchCalls = 0;
  steamLaunchCalls: number[] = [];
  steamGames: SteamGame[] = [{
    appId: 730,
    name: "Counter-Strike 2",
    installDir: "/steam/cs2",
    manifestPath: "/steam/appmanifest_730.acf",
  }];
  launchResult: Promise<string> | null = null;

  async getStatus() {
    return structuredClone(this.status);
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
    return structuredClone(this.steamGames);
  }
  async gamescopeLaunchOptions() {
    this.launchCalls += 1;
    if (this.launchResult) return this.launchResult;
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

  it("explains on Displays why Gamescope cannot physically test a profile", async () => {
    const user = userEvent.setup();
    render(<App api={new GamescopeApi()} />);
    await screen.findByRole("heading", { name: "Rust" });

    await user.click(screen.getByRole("button", { name: "Displays" }));

    expect(
      await screen.findByText(/Physical profile testing is unavailable on Gamescope/i),
    ).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Test profile" })).not.toBeInTheDocument();
  });

  it("generates and copies exact Gamescope launch options with Steam instructions", async () => {
    const api = new GamescopeApi();
    const user = userEvent.setup();
    writeClipboardText.mockClear();
    render(<App api={api} />);
    await screen.findByRole("heading", { name: "Rust" });

    await user.click(screen.getByRole("button", { name: "Generate launch options" }));

    const launchOptions =
      "gamescope -w 1920 -h 1440 -W 2560 -H 1440 -r 240 -S stretch -f -- %command%";
    expect(await screen.findByText(launchOptions)).toBeInTheDocument();
    expect(screen.getByText("steam://rungameid/252490")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Copy launch options" }));
    expect(writeClipboardText).toHaveBeenCalledWith(launchOptions);
    expect(await screen.findByText("Launch options copied.")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Open in Steam" }));
    expect(api.steamLaunchCalls).toEqual([252490]);
    expect(await screen.findByText("Opening Rust in Steam.")).toBeInTheDocument();
  });

  it("invalidates generated launch options as soon as a Gamescope argument changes", async () => {
    const user = userEvent.setup();
    render(<App api={new GamescopeApi()} />);
    await screen.findByRole("heading", { name: "Rust" });
    await user.click(screen.getByRole("button", { name: "Generate launch options" }));
    expect(await screen.findByRole("button", { name: "Open in Steam" })).toBeInTheDocument();

    await user.click(screen.getByRole("radio", { name: "Fit" }));

    expect(screen.queryByRole("button", { name: "Copy launch options" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Open in Steam" })).not.toBeInTheDocument();
  });

  it("ignores an older launch-option response that resolves after the draft changes", async () => {
    let resolveLaunch: (options: string) => void = () => undefined;
    const api = new GamescopeApi();
    api.launchResult = new Promise((resolve) => {
      resolveLaunch = resolve;
    });
    const user = userEvent.setup();
    render(<App api={api} />);
    await screen.findByRole("heading", { name: "Rust" });

    await user.click(screen.getByRole("button", { name: "Generate launch options" }));
    await user.click(screen.getByRole("radio", { name: "Fit" }));
    await act(async () => {
      resolveLaunch("stale gamescope options");
      await api.launchResult;
    });

    expect(screen.queryByText("stale gamescope options")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Open in Steam" })).not.toBeInTheDocument();
  });

  it("creates a Gamescope profile with the first supported scaler", async () => {
    const api = new GamescopeApi();
    api.status.capabilities.scalingNative = false;
    const user = userEvent.setup();
    render(<App api={api} />);
    await screen.findByRole("heading", { name: "Rust" });
    await user.click(screen.getByRole("button", { name: "Discover" }));
    await user.click(await screen.findByRole("button", { name: "Scan Steam" }));
    await user.click(await screen.findByRole("button", { name: "Create profile" }));

    expect(api.saveCalls.at(-1)?.displaySettings.scalingMode).toBe("stretch");
  });

  it("disables Steam profile creation with a full error when no scaler is supported", async () => {
    const api = new GamescopeApi();
    api.status.capabilities.scalingNative = false;
    api.status.capabilities.scalingStretch = false;
    api.status.capabilities.scalingFit = false;
    api.status.capabilities.scalingFill = false;
    api.status.capabilities.scalingInteger = false;
    const user = userEvent.setup();
    render(<App api={api} />);
    await screen.findByRole("heading", { name: "Rust" });
    await user.click(screen.getByRole("button", { name: "Discover" }));
    await user.click(await screen.findByRole("button", { name: "Scan Steam" }));

    expect(await screen.findByText("No supported scaling mode is available.")).toBeInTheDocument();
    expect(screen.getByText("unsupported_scaling_mode")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Create profile" })).toBeDisabled();
    expect(api.saveCalls).toEqual([]);
  });
});
