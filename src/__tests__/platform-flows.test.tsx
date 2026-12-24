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
  FoundGames,
  GameProfile,
  StretchedXApi,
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

const monitor = (
  id: string, name: string, width: number, height: number, hertz: number,
): Display => ({
  id, name, primary: false,
  nativeResolution: { width, height },
  currentMode: { resolution: { width, height }, refreshRateMillihertz: hertz * 1000 },
  availableModes: [
    { resolution: { width, height }, refreshRateMillihertz: 60_000 },
    { resolution: { width, height }, refreshRateMillihertz: hertz * 1000 },
  ],
});

class GamescopeApi implements StretchedXApi {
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
  displays: Display[] = [];

  async getStatus() {
    return structuredClone(this.status);
  }
  async listProfiles() {
    return [structuredClone(gamescopeProfile)];
  }
  async listDisplays(): Promise<Display[]> {
    if (this.displays.length > 0) return structuredClone(this.displays);
    throw {
      category: "unsupported",
      code: "unsupported_display_enumeration",
      message: "Your monitors could not be detected.",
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
  async findGames(): Promise<FoundGames> {
    return { running: [], steam: structuredClone(this.steamGames), errors: [] };
  }
  async chooseProgram() {
    return null;
  }
  async gamescopeLaunchOptions() {
    this.launchCalls += 1;
    if (this.launchResult) return this.launchResult;
    return "gamescope -w 1920 -h 1440 -W 2560 -H 1440 -r 240 -S stretch -f -- %command%";
  }
  async launchSteamGame(appId: number) {
    this.steamLaunchCalls.push(appId);
  }
  async setAutomationPaused() {}
  async saveSettings() {}
  async listen(handlers: AppEventHandlers) {
    this.handlers = handlers;
    return () => {
      this.handlers = null;
    };
  }
}

describe("platform-specific flows", () => {
  it("keeps working when no monitor can be detected", async () => {
    render(<App api={new GamescopeApi()} />);

    expect(await screen.findByRole("heading", { name: "Rust" })).toBeInTheDocument();
    expect(screen.queryByLabelText("Loading profiles")).not.toBeInTheDocument();
    expect(
      screen.getByText("Choose your monitor's resolution and refresh rate in each profile."),
    ).toBeInTheDocument();
  });

  it("does not claim automation is active when games are only launched", async () => {
    render(<App api={new GamescopeApi()} />);
    await screen.findByRole("heading", { name: "Rust" });

    expect(screen.getByText("Games start through Steam launch options")).toBeInTheDocument();
    expect(screen.queryByText(/Automation active/)).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Pause automation" })).not.toBeInTheDocument();
  });

  it("does not claim automation is active when displays cannot be changed", async () => {
    const api = new GamescopeApi();
    api.status.backend = { kind: "unsupported", name: "Unavailable" };
    api.status.capabilities.launchWrapping = false;
    render(<App api={api} />);
    await screen.findByRole("heading", { name: "Rust" });

    expect(screen.getByText("Display changes are unavailable")).toBeInTheDocument();
    expect(screen.queryByText(/Automation active/)).not.toBeInTheDocument();
  });

  it("hides background settings that do nothing for launch-only profiles", async () => {
    const user = userEvent.setup();
    render(<App api={new GamescopeApi()} />);
    await screen.findByRole("heading", { name: "Rust" });

    await user.click(screen.getByRole("button", { name: "Settings" }));

    expect(await screen.findByText(/only prepares launch options on this computer/)).toBeInTheDocument();
    expect(screen.queryByRole("switch", { name: "Start with OS" })).not.toBeInTheDocument();
    expect(screen.queryByRole("switch", { name: "Close to tray" })).not.toBeInTheDocument();
    expect(screen.queryByLabelText("Watcher polling")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Save settings" })).not.toBeInTheDocument();
  });

  it("offers common refresh rates when no monitor can be detected", async () => {
    const user = userEvent.setup();
    render(<App api={new GamescopeApi()} />);
    await screen.findByRole("heading", { name: "Rust" });

    await user.click(screen.getByRole("combobox", { name: "Refresh Rate" }));

    for (const rate of [60, 144, 165, 240, 360]) {
      expect(screen.getByRole("option", { name: `${rate} Hz` })).toBeInTheDocument();
    }
  });

  it("keeps the shape when an undetected monitor's resolution is corrected by hand", async () => {
    const user = userEvent.setup();
    render(<App api={new GamescopeApi()} />);
    await screen.findByRole("heading", { name: "Rust" });

    await user.click(screen.getByRole("combobox", { name: "Output Resolution" }));
    await user.click(screen.getByRole("option", { name: "1920 × 1080" }));

    expect(screen.getByRole("radio", { name: "4:3" })).toBeChecked();
    expect(screen.getByRole("combobox", { name: "Game Resolution" })).toHaveTextContent("1440 × 1080");
  });

  it("creates a launch profile from the detected monitor", async () => {
    const api = new GamescopeApi();
    api.displays = [monitor("DP-1", "LG ULTRAGEAR", 3440, 1440, 175)];
    const user = userEvent.setup();
    render(<App api={api} />);
    await screen.findByRole("heading", { name: "Rust" });
    await user.click(screen.getByRole("button", { name: "Add game" }));
    await user.click(await screen.findByRole("button", { name: /Counter-Strike 2/ }));
    await user.click(screen.getByRole("button", { name: "Add game" }));

    expect(api.saveCalls.at(-1)).toMatchObject({
      targetDisplayId: "DP-1",
      displaySettings: {
        outputResolution: { width: 3440, height: 1440 }, refreshRateMillihertz: 175_000,
      },
      automationRules: { applyOnProcessStart: false, restoreOnFinalProcessExit: false },
      enabled: false,
    });
  });

  it("only offers Steam games where programs cannot be watched", async () => {
    const user = userEvent.setup();
    render(<App api={new GamescopeApi()} />);
    await screen.findByRole("heading", { name: "Rust" });

    await user.click(screen.getByRole("button", { name: "Add game" }));

    expect(await screen.findByRole("searchbox", { name: "Search Steam games" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Browse for its .exe" })).not.toBeInTheDocument();
    await user.click(await screen.findByRole("button", { name: /Counter-Strike 2/ }));
    expect(screen.queryByRole("group", { name: "Switch when this program starts" })).not.toBeInTheDocument();
    expect(screen.queryByRole("switch")).not.toBeInTheDocument();
  });

  it("lets a launch profile follow another monitor and remembers it", async () => {
    const api = new GamescopeApi();
    api.displays = [
      monitor("DP-1", "Main", 2560, 1440, 240), monitor("HDMI-A-1", "TV", 3840, 2160, 120),
    ];
    const user = userEvent.setup();
    render(<App api={api} />);
    await screen.findByRole("heading", { name: "Rust" });
    expect(screen.getByRole("combobox", { name: "Monitor" })).toHaveTextContent("Main");

    await user.click(screen.getByRole("combobox", { name: "Monitor" }));
    await user.click(screen.getByRole("option", { name: "TV" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));

    expect(await screen.findByText("Changes saved.")).toBeInTheDocument();
    expect(api.saveCalls.at(-1)).toMatchObject({
      targetDisplayId: "HDMI-A-1",
      displaySettings: {
        gameResolution: { width: 2880, height: 2160 },
        outputResolution: { width: 3840, height: 2160 },
      },
    });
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
    await user.click(screen.getByRole("button", { name: "Add game" }));
    await user.click(await screen.findByRole("button", { name: /Counter-Strike 2/ }));
    await user.click(screen.getByRole("button", { name: "Add game" }));

    expect(api.saveCalls.at(-1)?.displaySettings.scalingMode).toBe("stretch");
  });

  it("explains why no game can be added when no scaler is supported", async () => {
    const api = new GamescopeApi();
    api.status.capabilities.scalingNative = false;
    api.status.capabilities.scalingStretch = false;
    api.status.capabilities.scalingFit = false;
    api.status.capabilities.scalingFill = false;
    api.status.capabilities.scalingInteger = false;
    const user = userEvent.setup();
    render(<App api={api} />);
    await screen.findByRole("heading", { name: "Rust" });
    await user.click(screen.getByRole("button", { name: "Add game" }));
    await user.click(await screen.findByRole("button", { name: /Counter-Strike 2/ }));

    expect(await screen.findByText("No supported scaling mode is available.")).toBeInTheDocument();
    expect(screen.getByText("unsupported_scaling_mode")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Add game" })).toBeDisabled();
    expect(api.saveCalls).toEqual([]);
  });
});
