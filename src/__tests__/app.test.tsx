import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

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

const capabilities: AppStatus["capabilities"] = {
  gameResolution: true,
  outputResolution: true,
  refreshRate: true,
  scalingStretch: true,
  scalingFit: true,
  scalingFill: true,
  scalingInteger: true,
  scalingNative: true,
  physicalSwitching: false,
  snapshotRestoration: true,
  launchWrapping: true,
};

const status: AppStatus = {
  backend: { kind: "gamescope", name: "Gamescope" },
  capabilities,
  automationPaused: false,
  activeProfileIds: [],
  recovery: { state: "none" },
  testSecondsRemaining: null,
  shuttingDown: false,
};

const profile: GameProfile = {
  schemaVersion: 1,
  id: "profile-rust",
  game: {
    id: "game-rust",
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

const display: Display = {
  id: "display-main",
  name: "Gigabyte FO27Q2",
  currentMode: {
    resolution: { width: 2560, height: 1440 },
    refreshRateMillihertz: 240_000,
  },
  availableModes: [
    {
      resolution: { width: 2560, height: 1440 },
      refreshRateMillihertz: 240_000,
    },
  ],
  primary: true,
};

const settings: AppSettings = {
  startWithOs: false,
  closeToTray: true,
  watcherPollIntervalMs: 500,
};

class MemoryApi implements GameResXApi {
  status = structuredClone(status);
  profiles = [structuredClone(profile)];
  displays = [structuredClone(display)];
  settings = structuredClone(settings);
  steamGames: SteamGame[] = [
    {
      appId: 730,
      name: "Counter-Strike 2",
      installDir: "/steam/cs2",
      manifestPath: "/steam/appmanifest_730.acf",
    },
  ];
  handlers: AppEventHandlers | null = null;

  async getStatus() {
    return structuredClone(this.status);
  }
  async listProfiles() {
    return structuredClone(this.profiles);
  }
  async listDisplays() {
    return structuredClone(this.displays);
  }
  async getSettings() {
    return structuredClone(this.settings);
  }
  async saveProfile(next: GameProfile) {
    this.profiles = this.profiles.map((item) =>
      item.id === next.id ? structuredClone(next) : item,
    );
  }
  async deleteProfile(profileId: string) {
    this.profiles = this.profiles.filter((item) => item.id !== profileId);
  }
  async applyProfile() {}
  async restoreDesktop() {}
  async testProfile(profileId: string) {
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
    this.status = {
      ...this.status,
      activeProfileIds: [],
      testSecondsRemaining: null,
    };
    this.handlers?.onStatus(structuredClone(this.status));
  }
  async discoverSteam() {
    return structuredClone(this.steamGames);
  }
  async gamescopeLaunchOptions() {
    return "gamescope -w 1920 -h 1440 -- %command%";
  }
  async saveSettings(next: AppSettings) {
    this.settings = structuredClone(next);
  }
  async listen(handlers: AppEventHandlers) {
    this.handlers = handlers;
    return () => {
      this.handlers = null;
    };
  }
}

async function renderLoaded(api = new MemoryApi()) {
  const user = userEvent.setup();
  render(<App api={api} />);
  await screen.findByRole("heading", { name: "Rust" });
  return { api, user };
}

describe("GameResX app", () => {
  it("edits a profile with presets and saves the visible draft", async () => {
    const { user } = await renderLoaded();

    await user.click(screen.getByRole("radio", { name: "Performance 4:3" }));

    expect(screen.getByText("1.333×")).toBeInTheDocument();
    expect(screen.getByText("−66.7%")).toBeInTheDocument();

    await user.clear(screen.getByLabelText("Executable"));
    await user.type(screen.getByLabelText("Executable"), "Rust.exe");
    await user.click(screen.getByRole("button", { name: "Save changes" }));

    expect(await screen.findByText("Changes saved.")).toBeInTheDocument();
  });

  it("disables unsupported capability controls with an explanation", async () => {
    const api = new MemoryApi();
    api.status.capabilities.refreshRate = false;
    api.status.capabilities.gameResolution = false;
    api.status.capabilities.outputResolution = false;

    await renderLoaded(api);

    expect(screen.getByRole("combobox", { name: "Refresh Rate" })).toBeDisabled();
    expect(screen.getByRole("combobox", { name: "Game Resolution Width" })).toBeDisabled();
    expect(screen.getByRole("combobox", { name: "Output Resolution Width" })).toBeDisabled();
    expect(
      screen.getByText("Gamescope cannot set refresh rate."),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Gamescope cannot set game resolution."),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Gamescope cannot set output resolution."),
    ).toBeInTheDocument();
  });

  it("navigates to Discover and creates a Steam profile", async () => {
    const { user } = await renderLoaded();

    await user.click(screen.getByRole("button", { name: "Discover" }));
    expect(
      await screen.findByRole("heading", { name: "Discover Steam games" }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Scan Steam" }));
    expect(await screen.findByText("Counter-Strike 2")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Create profile" }));
    expect(await screen.findByRole("heading", { name: "Counter-Strike 2" })).toBeInTheDocument();
  });

  it("shows a useful empty state when no displays are connected", async () => {
    const api = new MemoryApi();
    api.displays = [];
    const { user } = await renderLoaded(api);

    await user.click(screen.getByRole("button", { name: "Displays" }));

    expect(await screen.findByText("No displays found")).toBeInTheDocument();
  });

  it("keeps critical recovery errors persistently visible", async () => {
    const { api } = await renderLoaded();

    act(() => {
      api.handlers?.onCritical({
        category: "recovery",
        code: "restore_failed",
        message: "Could not restore the captured desktop mode.",
        platformCode: 87,
      });
    });

    expect(screen.getByRole("alert")).toHaveTextContent(
      "Could not restore the captured desktop mode.",
    );
    expect(screen.getByRole("alert")).toHaveTextContent("restore_failed · 87");
  });

  it("offers a safe revert during profile testing and closes after revert", async () => {
    const { user } = await renderLoaded();

    await user.click(screen.getByRole("button", { name: "Test profile" }));
    expect(
      await screen.findByRole("dialog", { name: "Testing display profile" }),
    ).toBeInTheDocument();
    expect(screen.getByText("15 seconds")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Revert now" }));
    await waitFor(() => {
      expect(
        screen.queryByRole("dialog", { name: "Testing display profile" }),
      ).not.toBeInTheDocument();
    });
  });
});
