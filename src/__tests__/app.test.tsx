import { act, render, screen, waitFor, within } from "@testing-library/react";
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
import { settleEventListeners } from "@/lib/tauri";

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

const profile: GameProfile = {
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
  calls: string[] = [];
  saveCalls: GameProfile[] = [];
  applyCalls: string[] = [];
  testCalls: string[] = [];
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
  async discoverSteam() {
    return structuredClone(this.steamGames);
  }
  async gamescopeLaunchOptions() {
    return "gamescope -w 1920 -h 1440 -- %command%";
  }
  async launchSteamGame() {}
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

async function renderLoaded(api = new MemoryApi()) {
  const user = userEvent.setup();
  render(<App api={api} />);
  await screen.findByRole("heading", { name: "Rust" });
  return { api, user };
}

describe("GameResX app", () => {
  it("labels recovery safety with the actual fifteen-second test timeout", async () => {
    render(<App api={new MemoryApi()} />);

    await screen.findByRole("heading", { name: "Rust" });

    expect(screen.getByText(/Default 15s/)).toBeInTheDocument();
  });

  it("discloses native Windows stretch behavior and shows every required derived fact", async () => {
    await renderLoaded();

    expect(
      screen.getByText(/uses your existing GPU or monitor scaling configuration/i),
    ).toBeInTheDocument();
    const derived = screen.getByRole("region", { name: "Derived" });
    expect(within(derived).getByText("Rendered megapixels")).toBeInTheDocument();
    expect(within(derived).getByText("2.76 Mpx")).toBeInTheDocument();
    expect(within(derived).getByText("Native megapixels")).toBeInTheDocument();
    expect(within(derived).getByText("3.69 Mpx")).toBeInTheDocument();
    expect(within(derived).getByText("Pixel reduction")).toBeInTheDocument();
    expect(within(derived).getByText("−25%")).toBeInTheDocument();
  });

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
    expect(screen.getByRole("combobox", { name: "Game Resolution" })).toBeDisabled();
    expect(screen.getByRole("combobox", { name: "Output Resolution" })).toBeDisabled();
    expect(
      screen.getByText("Windows native cannot set refresh rate."),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Windows native cannot set game resolution."),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Windows native cannot set output resolution."),
    ).toBeInTheDocument();
  });

  it("navigates to Discover and creates a Steam profile", async () => {
    const { api, user } = await renderLoaded();

    await user.click(screen.getByRole("button", { name: "Discover" }));
    expect(
      await screen.findByRole("heading", { name: "Discover Steam games" }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Scan Steam" }));
    expect(await screen.findByText("Counter-Strike 2")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Create profile" }));
    expect(await screen.findByRole("heading", { name: "Counter-Strike 2" })).toBeInTheDocument();
    expect(screen.getByLabelText("Executable")).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByRole("button", { name: "Save changes" })).toBeDisabled();
    expect(api.saveCalls.at(-1)?.enabled).toBe(false);
    expect(api.saveCalls.at(-1)?.game.executableMatchers).toEqual([]);
  });

  it("groups discovered games by Steam library", async () => {
    const api = new MemoryApi();
    api.steamGames = [
      { appId: 730, name: "Counter-Strike 2", installDir: "/steam-a/common/Counter-Strike 2", manifestPath: "/steam-a/steamapps/appmanifest_730.acf" },
      { appId: 1145360, name: "Hades", installDir: "/steam-b/common/Hades", manifestPath: "/steam-b/steamapps/appmanifest_1145360.acf" },
    ];
    const { user } = await renderLoaded(api);

    await user.click(screen.getByRole("button", { name: "Discover" }));
    await user.click(screen.getByRole("button", { name: "Scan Steam" }));

    expect(await screen.findByRole("heading", { name: "Steam library · /steam-a" })).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Steam library · /steam-b" })).toBeInTheDocument();
  });

  it("shows a useful empty state when no displays are connected", async () => {
    const api = new MemoryApi();
    api.displays = [];
    const { user } = await renderLoaded(api);

    expect(screen.getByRole("combobox", { name: "Monitor" })).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByText("Select an available monitor before saving this profile.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Apply profile" })).toBeDisabled();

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
    expect(screen.getByRole("alert")).toHaveTextContent("restore_failed · platform 87");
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

  it("selects and safely tests a profile from Displays with an explicit timeout", async () => {
    let finishTest: () => void = () => undefined;
    const api = new MemoryApi();
    api.profiles.push({
      ...structuredClone(profile),
      id: "33333333-3333-4333-8333-333333333333",
      game: { ...structuredClone(profile.game), name: "Hades" },
    });
    api.testResult = new Promise<void>((resolve) => {
      finishTest = resolve;
    });
    const { user } = await renderLoaded(api);

    await user.click(screen.getByRole("button", { name: "Displays" }));
    expect(await screen.findByText(/auto-reverts after 15 seconds/i)).toBeInTheDocument();
    const profileSelect = screen.getByRole("combobox", { name: "Profile" });
    expect(profileSelect).toHaveAttribute("aria-describedby", "display-test-help");
    await user.click(profileSelect);
    await user.click(screen.getByRole("option", { name: "Hades" }));
    await user.click(screen.getByRole("button", { name: "Test profile" }));

    expect(api.testCalls).toEqual(["33333333-3333-4333-8333-333333333333"]);
    expect(screen.getByRole("button", { name: "Testing profile…" })).toBeDisabled();
    finishTest();
    expect(
      await screen.findByRole("dialog", { name: "Testing display profile" }),
    ).toBeInTheDocument();
  });

  it("keeps a typed Displays test failure visible and actionable", async () => {
    const api = new MemoryApi();
    api.testError = {
      category: "backend", code: "mode_rejected",
      message: "The driver rejected this display mode.", platformCode: 87,
    };
    const { user } = await renderLoaded(api);

    await user.click(screen.getByRole("button", { name: "Displays" }));
    await user.click(await screen.findByRole("button", { name: "Test profile" }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("The driver rejected this display mode.");
    expect(alert).toHaveTextContent("mode_rejected · platform 87");
    expect(screen.getByRole("button", { name: "Test profile" })).toBeEnabled();
  });

  it("gates Displays testing when there is no profile", async () => {
    const api = new MemoryApi();
    api.profiles = [];
    const user = userEvent.setup();
    render(<App api={api} />);
    await screen.findByText("No profiles yet");

    await user.click(screen.getByRole("button", { name: "Displays" }));

    expect(await screen.findByText(/Create a profile before testing/i)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Test profile" })).toBeDisabled();
    expect(screen.queryByRole("combobox", { name: "Profile" })).not.toBeInTheDocument();
  });

  it("gates Displays testing when snapshot restoration is unavailable", async () => {
    const api = new MemoryApi();
    api.status.capabilities.snapshotRestoration = false;
    const { user } = await renderLoaded(api);

    await user.click(screen.getByRole("button", { name: "Displays" }));

    expect(await screen.findByText(/cannot safely test physical profiles/i)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Test profile" })).toBeDisabled();
    expect(api.testCalls).toEqual([]);
  });

  it("persists a dirty profile before Apply so the backend uses visible values", async () => {
    const { api, user } = await renderLoaded();
    await user.clear(screen.getByLabelText("Executable"));
    await user.type(screen.getByLabelText("Executable"), "Rust.exe");
    expect(screen.getByText("Unsaved changes")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Apply profile" }));

    await waitFor(() => expect(api.calls).toEqual(["save", "apply"]));
    expect(api.saveCalls.at(-1)?.game.executableMatchers[0]?.executableName).toBe("Rust.exe");
  });

  it("does not apply when saving a dirty draft fails and preserves AppError details", async () => {
    const api = new MemoryApi();
    api.saveError = {
      category: "storage", code: "profile_write_failed",
      message: "The profile file is read-only.", platformCode: 5,
    };
    const { user } = await renderLoaded(api);
    await user.clear(screen.getByLabelText("Executable"));
    await user.type(screen.getByLabelText("Executable"), "Rust.exe");
    await user.click(screen.getByRole("button", { name: "Apply profile" }));

    expect(await screen.findByText("The profile file is read-only.")).toBeInTheDocument();
    expect(screen.getByText("profile_write_failed · platform 5")).toBeInTheDocument();
    expect(api.applyCalls).toEqual([]);
  });

  it("offers only real resolution pairs and filters refresh rates for the output mode", async () => {
    const { user } = await renderLoaded();
    await user.click(screen.getByRole("combobox", { name: "Output Resolution" }));
    expect(screen.getByRole("option", { name: "1920 × 1080" })).toBeInTheDocument();
    expect(screen.queryByRole("option", { name: "3440 × 1440" })).not.toBeInTheDocument();
    await user.click(screen.getByRole("option", { name: "1920 × 1080" }));

    await user.click(screen.getByRole("combobox", { name: "Refresh Rate" }));
    expect(screen.getByRole("option", { name: "System default" })).toBeInTheDocument();
    expect(screen.getByRole("option", { name: "60 Hz" })).toBeInTheDocument();
    expect(screen.queryByRole("option", { name: "240 Hz" })).not.toBeInTheDocument();
  });

  it("reconciles resolution and refresh when the selected monitor changes", async () => {
    const api = new MemoryApi();
    api.displays.push({
      id: "display-projector", name: "Projector", primary: false,
      currentMode: { resolution: { width: 1280, height: 720 }, refreshRateMillihertz: 60_000 },
      availableModes: [{ resolution: { width: 1280, height: 720 }, refreshRateMillihertz: 60_000 }],
    });
    const { user } = await renderLoaded(api);
    await user.click(screen.getByRole("combobox", { name: "Monitor" }));
    await user.click(screen.getByRole("option", { name: "Projector" }));

    expect(screen.getByRole("combobox", { name: "Game Resolution" })).toHaveTextContent("1280 × 720");
    expect(screen.getByRole("combobox", { name: "Output Resolution" })).toHaveTextContent("1280 × 720");
    expect(screen.getByRole("combobox", { name: "Refresh Rate" })).toHaveTextContent("System default");
  });

  it("refreshes operational state after applied events and surfaces automation failures", async () => {
    const { api } = await renderLoaded();
    const initialStatusCalls = api.getStatusCalls;
    const initialDisplayCalls = api.listDisplayCalls;
    act(() => api.handlers?.onAutomation({ type: "applied", profileId: profile.id, processIds: [42] }));
    await waitFor(() => expect(api.getStatusCalls).toBe(initialStatusCalls + 1));
    expect(api.listDisplayCalls).toBe(initialDisplayCalls + 1);

    act(() => api.handlers?.onAutomation({
      type: "apply_failed", profileId: profile.id,
      error: { category: "backend", code: "mode_rejected", message: "The driver rejected the mode.", platformCode: 87 },
    }));
    expect(screen.getByText("The driver rejected the mode.")).toBeInTheDocument();
    expect(screen.getByText("mode_rejected · platform 87")).toBeInTheDocument();
  });

  it("keeps a destructive dialog open and actionable when delete fails", async () => {
    const api = new MemoryApi();
    api.deleteError = { category: "storage", code: "delete_failed", message: "Profile is locked.", platformCode: null };
    const { user } = await renderLoaded(api);
    await user.click(screen.getByRole("button", { name: "Delete profile" }));
    const dialog = await screen.findByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Delete profile" }));

    expect(await within(dialog).findByText("Profile is locked.")).toBeInTheDocument();
    expect(within(dialog).getByText("delete_failed")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: "Cancel" })).toBeEnabled();
  });

  it("preserves a pristine-aware settings draft across navigation and validates polling", async () => {
    const { api, user } = await renderLoaded();
    await user.click(screen.getByRole("button", { name: "Settings" }));
    const autostart = await screen.findByRole("switch", { name: "Start with OS" });
    await user.click(autostart);
    await user.clear(screen.getByLabelText("Watcher polling"));
    await user.type(screen.getByLabelText("Watcher polling"), "50");
    expect(screen.getByText("Enter a value from 100 through 60000.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Save settings" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Games" }));
    await user.click(screen.getByRole("button", { name: "Settings" }));
    expect(await screen.findByRole("switch", { name: "Start with OS" })).toBeChecked();
    expect(screen.getByLabelText("Watcher polling")).toHaveValue(50);
    await user.clear(screen.getByLabelText("Watcher polling"));
    await user.type(screen.getByLabelText("Watcher polling"), "100");
    await user.click(screen.getByRole("button", { name: "Save settings" }));
    await waitFor(() => expect(api.settings.startWithOs).toBe(true));
    expect(api.settings.watcherPollIntervalMs).toBe(100);
  });

  it("keeps the test countdown open on action failure with timer and progress semantics", async () => {
    const api = new MemoryApi();
    api.revertError = { category: "recovery", code: "revert_failed", message: "Could not restore the display.", platformCode: 31 };
    const { user } = await renderLoaded(api);
    await user.click(screen.getByRole("button", { name: "Test profile" }));
    const dialog = await screen.findByRole("dialog", { name: "Testing display profile" });
    expect(within(dialog).getByRole("timer")).toHaveTextContent("15 seconds");
    expect(within(dialog).getByRole("progressbar", { name: "Test time remaining" })).toHaveAttribute("aria-valuetext", "15 seconds remaining");
    await user.click(within(dialog).getByRole("button", { name: "Revert now" }));
    expect(await within(dialog).findByText("Could not restore the display.")).toBeInTheDocument();
    expect(within(dialog).getByText("revert_failed · platform 31")).toBeInTheDocument();
  });

  it("surfaces listener setup failures without discarding loaded pages", async () => {
    const api = new MemoryApi();
    api.listenError = { category: "internal", code: "listener_setup_failed", message: "Event bridge unavailable.", platformCode: null };
    render(<App api={api} />);
    expect(await screen.findByRole("heading", { name: "Rust" })).toBeInTheDocument();
    expect(await screen.findByText("Event bridge unavailable.")).toBeInTheDocument();
    expect(screen.getByText("listener_setup_failed")).toBeInTheDocument();
  });
});

describe("event listener setup", () => {
  it("cleans up successful registrations when another registration fails", async () => {
    const firstCleanup = vi.fn();
    const secondCleanup = vi.fn();
    await expect(settleEventListeners([
      Promise.resolve(firstCleanup),
      Promise.reject({ code: "listener_failed", message: "Failed to subscribe." }),
      Promise.resolve(secondCleanup),
    ])).rejects.toMatchObject({ code: "listener_failed" });
    expect(firstCleanup).toHaveBeenCalledOnce();
    expect(secondCleanup).toHaveBeenCalledOnce();
  });
});
