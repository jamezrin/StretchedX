import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import { App } from "@/App";
import { display, MemoryApi } from "@/__tests__/memory-api";
import type { Program } from "@/lib/tauri";

const diablo: Program = {
  name: "Diablo IV", executableName: "Diablo IV.exe",
  icon: "data:image/png;base64,AA==", steamAppId: null,
};
const discord: Program = {
  name: "Discord", executableName: "Discord.exe", icon: null, steamAppId: null,
};
const counterStrike: Program = {
  name: "Counter-Strike 2", executableName: "cs2.exe", icon: null, steamAppId: 730,
};
const counterStrikeFolder = "D:\\Steam\\steamapps\\common\\Counter-Strike 2";

/** A first start: nothing added yet, two programs running. */
function freshApi() {
  const api = new MemoryApi();
  api.profiles = [];
  api.found.running = [diablo, discord];
  return api;
}

async function openAddGame(api = freshApi()) {
  const user = userEvent.setup();
  render(<App api={api} />);
  await user.click((await screen.findAllByRole("button", { name: "Add game" }))[0]);
  const dialog = await screen.findByRole("dialog", { name: "Add game" });
  await within(dialog).findByRole("button", { name: /Counter-Strike 2/ });
  return { api, user, dialog };
}

const addButton = () => screen.getByRole("button", { name: "Add game" });
const programs = () => within(screen.getByRole("group", { name: "Switch when this program starts" }));
const returnToWindow = () => act(async () => { window.dispatchEvent(new Event("focus")); });

describe("adding a game", () => {
  it("starts with an invitation that is not about Steam", async () => {
    render(<App api={freshApi()} />);

    expect(await screen.findByRole("heading", { name: "No games yet" })).toBeInTheDocument();
    expect(screen.getByText(
      "Add a game from any launcher. Stretched X changes your screen when it starts and puts it back when it closes.",
    )).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Discover" })).not.toBeInTheDocument();
  });

  it("shows running programs and Steam games without a scan", async () => {
    const { dialog } = await openAddGame();

    const running = within(within(dialog).getByRole("list", { name: "Running now" }));
    expect(running.getAllByRole("button").map((row) => row.textContent)).toEqual([
      "Diablo IVDiablo IV.exeRunning", "DDiscordDiscord.exeRunning",
    ]);
    const steam = within(within(dialog).getByRole("list", { name: "Steam" }));
    expect(steam.getByRole("button", { name: /Counter-Strike 2/ })).toHaveTextContent("Installed with Steam");
  });

  it("lists a running Steam game once", async () => {
    const api = freshApi();
    api.found.running = [counterStrike];
    const { dialog } = await openAddGame(api);

    expect(within(dialog).getAllByRole("button", { name: /Counter-Strike 2/ })).toHaveLength(1);
    expect(within(dialog).queryByRole("list", { name: "Steam" })).not.toBeInTheDocument();
  });

  it("searches names and program files", async () => {
    const { dialog, user } = await openAddGame();
    const search = within(dialog).getByRole("searchbox", { name: "Search running programs and Steam games" });

    await user.type(search, "counter");
    expect(within(dialog).queryByRole("button", { name: /Diablo/ })).not.toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: /Counter-Strike 2/ })).toBeInTheDocument();

    await user.clear(search);
    await user.type(search, "DISCORD.EXE");
    expect(within(dialog).getByRole("button", { name: /Discord/ })).toBeInTheDocument();

    await user.clear(search);
    await user.type(search, "zelda");
    expect(within(dialog).getByText("Nothing matches. Start the game, or browse for its .exe file."))
      .toBeInTheDocument();
  });

  it("adds a running game from any launcher in two clicks", async () => {
    const { api, dialog, user } = await openAddGame();

    await user.click(within(dialog).getByRole("button", { name: /Diablo IV/ }));
    expect(screen.getByRole("heading", { name: "Check and add" })).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Name" })).toHaveValue("Diablo IV");
    expect(screen.getByRole("radiogroup", { name: "Shape on Gigabyte FO27Q2" })).toBeInTheDocument();
    await user.click(addButton());

    expect(await screen.findByRole("heading", { name: "Diablo IV" })).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(api.saveCalls).toHaveLength(1);
    expect(api.saveCalls[0]).toMatchObject({
      game: { name: "Diablo IV", steamAppId: null, executableMatchers: [{ executableName: "Diablo IV.exe" }] },
      targetDisplayId: "display-main",
      displaySettings: {
        gameResolution: { width: 1920, height: 1440 },
        outputResolution: { width: 2560, height: 1440 },
        scalingMode: "stretch",
      },
      automationRules: { applyOnProcessStart: true, restoreOnFinalProcessExit: true },
      enabled: true,
    });
  });

  it("saves the name, shape and switches the user chose", async () => {
    const { api, dialog, user } = await openAddGame();
    await user.click(within(dialog).getByRole("button", { name: /Diablo IV/ }));

    await user.clear(screen.getByRole("textbox", { name: "Name" }));
    expect(addButton()).toBeDisabled();
    await user.type(screen.getByRole("textbox", { name: "Name" }), " Diablo ");
    await user.click(screen.getByRole("radio", { name: "Native" }));
    await user.click(screen.getByRole("switch", { name: "Put my desktop back when it closes" }));
    await user.click(addButton());

    await waitFor(() => expect(api.saveCalls).toHaveLength(1));
    expect(api.saveCalls[0]).toMatchObject({
      game: { name: "Diablo" },
      displaySettings: { gameResolution: { width: 2560, height: 1440 }, scalingMode: "native" },
      automationRules: { applyOnProcessStart: true, restoreOnFinalProcessExit: false },
    });
  });

  it("uses the main monitor", async () => {
    const api = freshApi();
    api.displays = [
      { ...structuredClone(display), id: "display-side", name: "Side", primary: false },
      {
        ...structuredClone(display), primary: true,
        currentMode: { resolution: { width: 1920, height: 1080 }, refreshRateMillihertz: 60_000 },
      },
    ];
    const { dialog, user } = await openAddGame(api);
    await user.click(within(dialog).getByRole("button", { name: /Diablo IV/ }));
    await user.click(addButton());

    await waitFor(() => expect(api.saveCalls).toHaveLength(1));
    expect(api.saveCalls[0].targetDisplayId).toBe("display-main");
    expect(api.saveCalls[0].displaySettings).toMatchObject({
      outputResolution: { width: 2560, height: 1440 }, refreshRateMillihertz: null,
    });
  });

  it("asks for the program of a Steam game that is not running, in that game's folder", async () => {
    const api = freshApi();
    api.picked = { ...counterStrike, name: "cs2" };
    const { dialog, user } = await openAddGame(api);

    await user.click(within(dialog).getByRole("button", { name: /Counter-Strike 2/ }));
    expect(addButton()).toBeDisabled();
    expect(screen.getByText("Choose its .exe, or start the game and come back here.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Browse for its .exe" }));

    expect(await programs().findByText("cs2.exe")).toBeInTheDocument();
    expect(api.pickFolders).toEqual([counterStrikeFolder]);
    await user.click(addButton());
    await waitFor(() => expect(api.saveCalls).toHaveLength(1));
    expect(api.saveCalls[0].game).toMatchObject({
      name: "Counter-Strike 2", steamAppId: 730, executableMatchers: [{ executableName: "cs2.exe" }],
    });
  });

  it("fills in the program once the user starts the Steam game and comes back", async () => {
    const { api, dialog, user } = await openAddGame();
    await user.click(within(dialog).getByRole("button", { name: /Counter-Strike 2/ }));

    api.found.running = [counterStrike, discord];
    await returnToWindow();

    expect(await programs().findByText("cs2.exe")).toBeInTheDocument();
    expect(programs().queryByText("Discord.exe")).not.toBeInTheDocument();
  });

  it("shows a game that was started after the list opened", async () => {
    const { api, dialog } = await openAddGame();
    expect(within(dialog).queryByText("ACMirage.exe")).not.toBeInTheDocument();

    api.found.running = [{ ...discord, name: "Assassin's Creed Mirage", executableName: "ACMirage.exe" }];
    await returnToWindow();

    expect(await within(dialog).findByText("ACMirage.exe")).toBeInTheDocument();
  });

  it("adds a program that is not listed by browsing for it", async () => {
    const api = freshApi();
    const { dialog, user } = await openAddGame(api);

    await user.click(within(dialog).getByRole("button", { name: "Browse for its .exe" }));
    expect(screen.getByRole("dialog", { name: "Add game" })).toBeInTheDocument();

    api.picked = { name: "Tetris", executableName: "tetris.exe", icon: null, steamAppId: null };
    await user.click(within(dialog).getByRole("button", { name: "Browse for its .exe" }));

    expect(await screen.findByRole("textbox", { name: "Name" })).toHaveValue("Tetris");
    expect(programs().getByText("tetris.exe")).toBeInTheDocument();
  });

  it("opens a game that was already added instead of adding it twice", async () => {
    const api = new MemoryApi();
    api.found.running = [
      { name: "Rust", executableName: "RUSTCLIENT.exe", icon: null, steamAppId: null }, diablo,
    ];
    const { dialog, user } = await openAddGame(api);

    const rust = within(dialog).getByRole("button", { name: /Rust/ });
    expect(rust).toHaveTextContent("Added");
    await user.click(rust);

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Rust" })).toBeInTheDocument();
    expect(api.saveCalls).toEqual([]);
  });

  it("warns that the screen changes at once when the game is already running", async () => {
    const { dialog, user } = await openAddGame();
    const warning = "Diablo IV is running, so your screen changes as soon as you add it.";

    await user.click(within(dialog).getByRole("button", { name: /Diablo IV/ }));
    expect(screen.getByText(warning)).toBeInTheDocument();

    await user.click(screen.getByRole("switch", { name: "Switch when the game starts" }));
    expect(screen.queryByText(warning)).not.toBeInTheDocument();
  });

  it("does not warn about a change that waiting automation will not make", async () => {
    const api = freshApi();
    api.status.automationPaused = true;
    const { dialog, user } = await openAddGame(api);

    await user.click(within(dialog).getByRole("button", { name: /Diablo IV/ }));

    expect(screen.queryByText(/so your screen changes as soon as/)).not.toBeInTheDocument();
  });

  it("accepts several programs, however their names are typed", async () => {
    const { api, dialog, user } = await openAddGame();
    await user.click(within(dialog).getByRole("button", { name: /Diablo IV/ }));

    await user.click(screen.getByRole("button", { name: "Add another program" }));
    await user.type(screen.getByRole("textbox", { name: "Program name" }), "\"D:\\Games\\Launcher.exe\"{Enter}");
    await user.click(screen.getByRole("button", { name: "Add another program" }));
    await user.type(screen.getByRole("textbox", { name: "Program name" }), "helper");
    await user.click(screen.getByRole("button", { name: "Add" }));
    await user.click(screen.getByRole("button", { name: "Add another program" }));
    await user.type(screen.getByRole("textbox", { name: "Program name" }), "launcher.EXE{Enter}");
    await user.click(screen.getByRole("button", { name: "Remove Diablo IV.exe" }));
    await user.click(addButton());

    await waitFor(() => expect(api.saveCalls).toHaveLength(1));
    expect(api.saveCalls[0].game.executableMatchers).toEqual([
      { executableName: "Launcher.exe" }, { executableName: "helper.exe" },
    ]);
  });

  it("goes back to the list without adding anything", async () => {
    const { api, dialog, user } = await openAddGame();
    await user.click(within(dialog).getByRole("button", { name: /Diablo IV/ }));

    await user.click(screen.getByRole("button", { name: "Back" }));

    expect(screen.getByRole("button", { name: /Discord/ })).toBeInTheDocument();
    expect(api.saveCalls).toEqual([]);
  });

  it("keeps what the user entered when saving fails", async () => {
    const api = freshApi();
    api.saveError = {
      category: "storage", code: "profile_write_failed",
      message: "The profile file is read-only.", platformCode: 5,
    };
    const { dialog, user } = await openAddGame(api);
    await user.click(within(dialog).getByRole("button", { name: /Diablo IV/ }));
    await user.type(screen.getByRole("textbox", { name: "Name" }), "!");
    await user.click(addButton());

    expect(await screen.findByText("The profile file is read-only.")).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Name" })).toHaveValue("Diablo IV!");
    expect(addButton()).toBeEnabled();
  });

  it("still lists running programs when Steam cannot be read", async () => {
    const api = freshApi();
    api.found.errors = [{
      category: "storage", code: "steam_library_unreadable",
      message: "Steam's library is damaged.", platformCode: null,
    }];
    const { dialog } = await openAddGame(api);

    expect(within(dialog).getByText("Steam's library is damaged.")).toBeInTheDocument();
    expect(within(dialog).getByRole("button", { name: /Diablo IV/ })).toBeInTheDocument();
  });

  it("reports a file picker that does not open", async () => {
    const api = freshApi();
    api.pickError = {
      category: "backend", code: "program_picker_failed",
      message: "Could not open the file picker.", platformCode: null,
    };
    const { dialog, user } = await openAddGame(api);

    await user.click(within(dialog).getByRole("button", { name: "Browse for its .exe" }));

    expect(await within(dialog).findByText("Could not open the file picker.")).toBeInTheDocument();
  });

  it("cannot add a game without a monitor", async () => {
    const api = freshApi();
    api.displays = [];
    const { dialog, user } = await openAddGame(api);
    await user.click(within(dialog).getByRole("button", { name: /Diablo IV/ }));

    expect(screen.getByText("Connect a monitor before adding a game.")).toBeInTheDocument();
    expect(addButton()).toBeDisabled();
  });
});
