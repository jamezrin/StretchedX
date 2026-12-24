import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";

import { chromium } from "playwright";
import { preview } from "vite";

const root = process.cwd();
const artifactDir = path.resolve(
  root, process.env.STRETCHEDX_QA_ARTIFACT_DIR ?? "docs/testing/artifacts",
);
const port = Number(process.env.STRETCHEDX_QA_PORT ?? 1420);
const externalUrl = process.env.STRETCHEDX_QA_URL;
const baseUrl = externalUrl ?? `http://127.0.0.1:${port}`;
const systemChromium = process.env.STRETCHEDX_CHROMIUM
  ?? (existsSync("/usr/bin/chromium") ? "/usr/bin/chromium" : undefined);
const launchOptions =
  "gamescope -w 1920 -h 1440 -W 2560 -H 1440 -r 144 -S stretch -f -- %command%";
const requiredViewports = [
  { width: 1440, height: 900 },
  { width: 900, height: 600 },
];
const conceptViewport = { width: 1586, height: 992 };

const profile = {
  schemaVersion: 1,
  id: "11111111-1111-4111-8111-111111111111",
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
    refreshRateMillihertz: 144000,
    scalingMode: "stretch",
    fullscreen: true,
  },
  automationRules: {
    applyOnProcessStart: false,
    restoreOnFinalProcessExit: false,
  },
  enabled: false,
};

const status = {
  backend: { kind: "gamescope", name: "Gamescope 3.16.25" },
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

const displays = [
  {
    id: "DP-1",
    name: "QA Monitor",
    nativeResolution: { width: 2560, height: 1440 },
    currentMode: { resolution: { width: 2560, height: 1440 }, refreshRateMillihertz: 144000 },
    availableModes: [
      { resolution: { width: 1920, height: 1080 }, refreshRateMillihertz: 60000 },
      { resolution: { width: 2560, height: 1440 }, refreshRateMillihertz: 60000 },
      { resolution: { width: 2560, height: 1440 }, refreshRateMillihertz: 144000 },
    ],
    primary: false,
  },
];

const settings = {
  schemaVersion: 1,
  startWithOs: false,
  closeToTray: true,
  watcherPollIntervalMs: 500,
};

const steamGames = [
  {
    appId: 730,
    name: "Counter-Strike 2",
    installDir: "/mnt/fast/SteamLibrary/steamapps/common/Counter-Strike Global Offensive",
    manifestPath: "/mnt/fast/SteamLibrary/steamapps/appmanifest_730.acf",
  },
  {
    appId: 1145360,
    name: "Hades",
    installDir: "/home/qa/.local/share/Steam/steamapps/common/Hades",
    manifestPath: "/home/qa/.local/share/Steam/steamapps/appmanifest_1145360.acf",
  },
];

const windowsStatus = {
  ...status,
  backend: { kind: "windows_native", name: "Windows native" },
  capabilities: {
    ...status.capabilities,
    scalingFill: false, scalingInteger: false,
    physicalSwitching: true, snapshotRestoration: true, launchWrapping: false,
  },
};
const windowsDisplays = [{
  id: "monitor-main",
  name: "QA Monitor",
  nativeResolution: { width: 2560, height: 1440 },
  currentMode: { resolution: { width: 2560, height: 1440 }, refreshRateMillihertz: 239970 },
  availableModes: [
    [1280, 1024], [1920, 1200], [1920, 1440], [2560, 1440],
  ].map(([width, height]) => ({ resolution: { width, height }, refreshRateMillihertz: 239970 })),
  primary: true,
}];
const iconFor = (colour) => `data:image/svg+xml;base64,${Buffer.from(
  `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><rect width="64" height="64" rx="12" fill="${colour}"/></svg>`,
).toString("base64")}`;
const running = [
  { name: "Diablo IV", executableName: "Diablo IV.exe", icon: iconFor("#7a2323"), steamAppId: null },
  {
    name: "A game whose publisher wrote a very long description of it, edition and all",
    executableName: "AVeryLongProgramNameWithoutAnySpacesInItThatStillHasToFit-Shipping.exe",
    icon: iconFor("#2f5d73"), steamAppId: null,
  },
  { name: "Discord", executableName: "Discord.exe", icon: null, steamAppId: null },
];

function installTauriMock(fixture) {
  const callbacks = new Map();
  let callbackId = 1;
  let eventId = 1;
  window.__qaInvocations = [];
  window.__qaClipboard = null;

  const waitForLoadingFixture = async () => {
    if (fixture.state === "loading") {
      await new Promise((resolve) => setTimeout(resolve, 10000));
    }
  };

  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    callbacks,
    transformCallback(callback, once = false) {
      const id = callbackId++;
      callbacks.set(id, { callback, once });
      return id;
    },
    unregisterCallback(id) {
      callbacks.delete(id);
    },
    async invoke(command, args = {}) {
      if (command === "plugin:clipboard-manager|write_text") {
        window.__qaClipboard = args.text;
        return null;
      }
      window.__qaInvocations.push({ command, args });
      switch (command) {
        case "plugin:event|listen":
          return eventId++;
        case "plugin:event|unlisten":
          return undefined;
        case "get_status":
          await waitForLoadingFixture();
          if (fixture.state === "error") {
            throw {
              category: "backend",
              code: "backend_probe_failed",
              message: "Gamescope capability detection failed.",
              platformCode: 5,
            };
          }
          return structuredClone(fixture.status);
        case "list_profiles":
          await waitForLoadingFixture();
          return ["empty", "add-game"].includes(fixture.state) ? [] : [structuredClone(fixture.profile)];
        case "list_displays":
          await waitForLoadingFixture();
          return structuredClone(fixture.displays);
        case "get_settings":
          await waitForLoadingFixture();
          return structuredClone(fixture.settings);
        case "find_games":
          return structuredClone({ running: fixture.running, steam: fixture.steamGames, errors: [] });
        case "choose_program":
          return { name: "cs2", executableName: "cs2.exe", icon: null, steamAppId: 730 };
        case "gamescope_launch_options":
          return fixture.launchOptions;
        case "launch_steam_game":
        case "save_profile":
        case "save_settings":
        case "delete_profile":
        case "apply_profile":
        case "restore_desktop":
        case "test_profile":
        case "keep_test":
        case "revert_test":
          return undefined;
        default:
          throw new Error(`Unexpected mocked invoke: ${command}`);
      }
    },
  };
}

const fixture = (state) => ({
  profile, settings, steamGames, launchOptions, state,
  ...(state === "add-game"
    ? { status: windowsStatus, displays: windowsDisplays, running }
    : { status, displays, running: [] }),
});

const geometry = (page) => page.evaluate(() => {
  const mainScroll = document.querySelector(".main-scroll");
  return {
    viewportWidth: document.documentElement.clientWidth,
    viewportHeight: document.documentElement.clientHeight,
    documentWidth: document.documentElement.scrollWidth,
    bodyWidth: document.body.scrollWidth,
    rootWidth: document.getElementById("root")?.scrollWidth ?? null,
    mainWidth: mainScroll?.scrollWidth ?? null,
    mainClientWidth: mainScroll?.clientWidth ?? null,
    mainScrollTop: mainScroll?.scrollTop ?? null,
  };
});

function assertNoOverflow(measurements) {
  assert(
    measurements.documentWidth <= measurements.viewportWidth,
    `document overflowed horizontally: ${JSON.stringify(measurements)}`,
  );
  assert(
    measurements.mainWidth === null
      || measurements.mainClientWidth === null
      || measurements.mainWidth <= measurements.mainClientWidth,
    `main pane overflowed horizontally: ${JSON.stringify(measurements)}`,
  );
}

async function assertApplicationIdentity(page) {
  assert.equal(await page.title(), "Stretched X");
  const rootTextLength = await page.locator("#root").innerText()
    .then((text) => text.trim().length);
  assert(rootTextLength > 20, "application root was blank or incomplete");
  assert.equal(await page.locator("vite-error-overlay").count(), 0, "Vite error overlay present");
  return rootTextLength;
}

async function assertFirstView(page) {
  await page.getByRole("heading", { name: "Rust" }).waitFor();
  const firstView = await page.evaluate(() => {
    const mainScroll = document.querySelector(".main-scroll");
    const heading = document.querySelector(".profile-header h1");
    const save = [...document.querySelectorAll("button")]
      .find((button) => button.textContent?.includes("Save changes"));
    const metric = (element) => {
      if (!(element instanceof HTMLElement)) return null;
      const rect = element.getBoundingClientRect();
      return {
        top: rect.top, right: rect.right, bottom: rect.bottom, left: rect.left,
        clientWidth: element.clientWidth, scrollWidth: element.scrollWidth,
        clientHeight: element.clientHeight, scrollHeight: element.scrollHeight,
      };
    };
    return {
      scrollTop: mainScroll?.scrollTop ?? null,
      heading: metric(heading),
      save: metric(save),
      labels: [...document.querySelectorAll(".derived-facts dt")].map((label) => ({
        text: label.textContent?.trim(),
        ...metric(label),
        textOverflow: getComputedStyle(label).textOverflow,
      })),
    };
  });
  assert.equal(firstView.scrollTop, 0, "first-view capture was not at scrollTop 0");
  for (const [name, metric] of [["profile heading", firstView.heading], ["save action", firstView.save]]) {
    assert(metric, `${name} was missing`);
    assert(metric.top >= 0 && metric.left >= 0, `${name} started outside the viewport`);
    assert(metric.right <= (await page.evaluate(() => innerWidth)), `${name} was clipped horizontally`);
    assert(metric.bottom <= (await page.evaluate(() => innerHeight)), `${name} was clipped vertically`);
  }
  assert.equal(firstView.labels.length, 5, "derived facts were incomplete");
  for (const label of firstView.labels) {
    assert.notEqual(label.textOverflow, "ellipsis", `${label.text} used ellipsis`);
    assert(label.scrollWidth <= label.clientWidth, `${label.text} clipped horizontally`);
    assert(label.scrollHeight <= label.clientHeight, `${label.text} clipped vertically`);
  }
  return firstView;
}

async function assertVisibleKeyboardFocus(page) {
  await page.getByRole("button", { name: "Stretched X home" }).focus();
  await page.keyboard.press("Tab");
  const focus = await page.evaluate(() => {
    const active = document.activeElement;
    if (!(active instanceof HTMLElement)) return null;
    const style = getComputedStyle(active);
    return {
      text: active.innerText.trim(),
      ariaLabel: active.getAttribute("aria-label"),
      focusVisible: active.matches(":focus-visible"),
      outlineColor: style.outlineColor,
      outlineStyle: style.outlineStyle,
      outlineWidth: style.outlineWidth,
      boxShadow: style.boxShadow,
    };
  });
  assert(focus?.focusVisible, "keyboard focus was not focus-visible");
  const visibleOutline = focus.outlineStyle !== "none"
    && focus.outlineWidth !== "0px"
    && !focus.outlineColor.includes("rgba(0, 0, 0, 0)");
  const visibleRing = (focus.boxShadow.match(/rgba?\([^)]+\)/g) ?? []).some(
    (color) => !color.startsWith("rgba(") || !/[, ]0\)$/.test(color),
  );
  assert(visibleOutline || visibleRing, "keyboard focus had no visible outline or ring");
  return focus;
}

async function assertDialogFits(page) {
  const fit = await page.getByRole("dialog").evaluate((dialog) => {
    const outer = dialog.getBoundingClientRect();
    const footer = dialog.querySelector('[data-slot="dialog-footer"]')?.getBoundingClientRect();
    return {
      inViewport: outer.top >= 0 && outer.left >= 0
        && outer.right <= innerWidth && outer.bottom <= innerHeight,
      footerVisible: !footer || footer.bottom <= outer.bottom + 1,
      clipped: [...dialog.querySelectorAll("*")]
        .filter((element) => element.getBoundingClientRect().right > outer.right + 1)
        .map((element) => element.className),
    };
  });
  assert(fit.inViewport && fit.footerVisible, `dialog did not fit: ${JSON.stringify(fit)}`);
  assert.deepEqual(fit.clipped, [], "dialog contents were clipped");
}

async function createScenario(browser, viewport, state) {
  const context = await browser.newContext({ viewport });
  const page = await context.newPage();
  const consoleErrors = [];
  const pageErrors = [];
  page.on("console", (message) => {
    if (message.type() === "error") consoleErrors.push(message.text());
  });
  page.on("pageerror", (error) => pageErrors.push(error.message));
  await page.addInitScript(installTauriMock, fixture(state));
  const response = await page.goto(baseUrl, { waitUntil: "domcontentloaded" });
  assert(response?.ok(), `page failed to load at ${viewport.width}×${viewport.height}`);
  return { context, page, consoleErrors, pageErrors };
}

async function finishScenario(run, viewport, state, details = {}) {
  await run.page.waitForTimeout(50);
  const measurements = await geometry(run.page);
  assertNoOverflow(measurements);
  assert.equal(run.consoleErrors.length, 0, `console errors: ${run.consoleErrors.join(" | ")}`);
  assert.equal(run.pageErrors.length, 0, `page errors: ${run.pageErrors.join(" | ")}`);
  telemetry.scenarios.push({
    state,
    viewport,
    rootTextLength: await assertApplicationIdentity(run.page),
    geometry: measurements,
    consoleErrors: run.consoleErrors,
    pageErrors: run.pageErrors,
    ...details,
  });
  await run.context.close();
}

await mkdir(artifactDir, { recursive: true });
const verification = await readFile(path.join(root, "docs/testing/v0.1-verification.md"), "utf8");
const acceptanceIds = [...verification.matchAll(/^\| ([A-Z]+-\d+) \|/gm)].map((match) => match[1]);
assert.equal(new Set(acceptanceIds).size, acceptanceIds.length, "acceptance matrix IDs were duplicated");

let previewServer;
let browser;
const telemetry = {
  command: "pnpm qa:e2e",
  url: baseUrl,
  generatedAt: new Date().toISOString(),
  preview: externalUrl ? "external Vite preview" : "self-hosted Vite preview",
  acceptanceMatrixRows: acceptanceIds.length,
  acceptanceMatrixIds: acceptanceIds,
  scenarios: [],
};

try {
  if (!externalUrl) {
    previewServer = await preview({
      root,
      preview: { host: "127.0.0.1", port, strictPort: true },
    });
  }
  browser = await chromium.launch(systemChromium
    ? { executablePath: systemChromium, headless: true }
    : { headless: true });
  telemetry.browser = await browser.version();

  for (const viewport of requiredViewports) {
    const firstViewRun = await createScenario(browser, viewport, "populated");
    const firstView = await assertFirstView(firstViewRun.page);
    await firstViewRun.page.screenshot({
      path: path.join(artifactDir, `final-first-view-${viewport.width}x${viewport.height}.png`),
    });
    await finishScenario(firstViewRun, viewport, "populated-first-view", { firstView });

    const loadingRun = await createScenario(browser, viewport, "loading");
    await loadingRun.page.getByLabel("Loading profiles").waitFor();
    await loadingRun.page.screenshot({
      path: path.join(artifactDir, `final-loading-${viewport.width}x${viewport.height}.png`),
    });
    await finishScenario(loadingRun, viewport, "loading");

    const emptyRun = await createScenario(browser, viewport, "empty");
    await emptyRun.page.getByRole("heading", { name: "No games yet" }).waitFor();
    await emptyRun.page.screenshot({
      path: path.join(artifactDir, `final-empty-${viewport.width}x${viewport.height}.png`),
    });
    await finishScenario(emptyRun, viewport, "empty");

    const errorRun = await createScenario(browser, viewport, "error");
    await errorRun.page.getByText("Stretched X could not load", { exact: true }).waitFor();
    await errorRun.page.getByText("backend_probe_failed · platform 5", { exact: true }).waitFor();
    await errorRun.page.screenshot({
      path: path.join(artifactDir, `final-error-${viewport.width}x${viewport.height}.png`),
    });
    await finishScenario(errorRun, viewport, "error");

    const focusRun = await createScenario(browser, viewport, "populated");
    await focusRun.page.getByRole("heading", { name: "Rust" }).waitFor();
    const focus = await assertVisibleKeyboardFocus(focusRun.page);
    assert.equal((await geometry(focusRun.page)).mainScrollTop, 0, "focus capture scrolled");
    await focusRun.page.screenshot({
      path: path.join(artifactDir, `final-keyboard-focus-${viewport.width}x${viewport.height}.png`),
    });
    await finishScenario(focusRun, viewport, "keyboard-focus", { focus });

    const interactionRun = await createScenario(browser, viewport, "populated");
    const page = interactionRun.page;
    await page.getByRole("heading", { name: "Rust" }).waitFor();
    await page.getByRole("button", { name: "Generate launch options" }).click();
    await page.getByText(launchOptions, { exact: true }).waitFor();
    await page.getByRole("button", { name: "Copy launch options" }).click();
    await page.getByText("Launch options copied.", { exact: true }).waitFor();
    assert.equal(await page.evaluate(() => window.__qaClipboard), launchOptions);
    await page.getByRole("button", { name: "Open in Steam" }).click();
    await page.getByText("Opening Rust in Steam.", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Add game" }).click();
    await page.getByRole("button", { name: /Counter-Strike 2/ }).waitFor();
    const steamOffered = await page.getByRole("list", { name: "Steam" }).getByRole("button").allInnerTexts();
    assert.equal(await page.getByRole("button", { name: /Browse/ }).count(), 0);
    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: "Displays" }).click();
    await page.getByText(/Physical profile testing is unavailable on Gamescope/i).waitFor();
    await page.getByRole("button", { name: "Settings" }).click();
    await page.getByRole("heading", { name: "Application settings", exact: true }).first().waitFor();
    await page.getByRole("button", { name: "Rust" }).click();
    await page.getByRole("heading", { name: "Rust" }).waitFor();
    await page.getByRole("button", { name: "Generate launch options" }).click();
    await page.getByText(launchOptions, { exact: true }).waitFor();
    await page.locator(".gamescope-launch").scrollIntoViewIfNeeded();
    assert((await geometry(page)).mainScrollTop > 0, "interaction capture did not reach lower Gamescope controls");
    await page.screenshot({
      path: path.join(artifactDir, `final-gamescope-interaction-${viewport.width}x${viewport.height}.png`),
    });
    const invocations = await page.evaluate(() => window.__qaInvocations);
    const launchInvoke = invocations.find((entry) => entry.command === "launch_steam_game");
    assert.deepEqual(launchInvoke?.args, { appId: 252490 });
    await finishScenario(interactionRun, viewport, "gamescope-interaction", {
      clipboard: await page.evaluate(() => window.__qaClipboard),
      launchSteamInvoke: launchInvoke,
      steamOffered,
    });
  }

  for (const viewport of requiredViewports) {
    const run = await createScenario(browser, viewport, "add-game");
    const { page } = run;
    const capture = (name) => page.screenshot({
      path: path.join(artifactDir, `final-add-game-${name}-${viewport.width}x${viewport.height}.png`),
    });
    await page.getByRole("heading", { name: "No games yet" }).waitFor();
    await capture("start");
    await page.locator(".app-main").getByRole("button", { name: "Add game" }).click();
    await page.getByRole("button", { name: /Diablo IV/ }).waitFor();
    assert.equal(
      await page.evaluate(() => document.activeElement?.getAttribute("type")), "search",
      "search was not ready to type in",
    );
    await assertDialogFits(page);
    await capture("list");

    await page.keyboard.type("counter");
    assert.equal(await page.getByRole("button", { name: /Diablo IV/ }).count(), 0);
    await page.getByRole("button", { name: /Counter-Strike 2/ }).click();
    assert(await page.getByRole("button", { name: "Add game" }).isDisabled());
    await assertDialogFits(page);
    await capture("needs-program");
    await page.getByRole("button", { name: "Browse for its .exe" }).click();
    await page.getByRole("button", { name: "Remove cs2.exe" }).waitFor();
    await page.getByRole("button", { name: "Back" }).click();

    await page.getByRole("button", { name: /Diablo IV/ }).click();
    await page.getByText(/is running, so your screen changes/).waitFor();
    await assertDialogFits(page);
    await capture("check");
    await page.keyboard.press("Enter");
    await page.getByRole("heading", { name: "Diablo IV" }).waitFor();
    await page.getByText("Diablo IV added.", { exact: true }).waitFor();
    await capture("added");
    const saved = (await page.evaluate(() => window.__qaInvocations))
      .filter((entry) => entry.command === "save_profile");
    assert.equal(saved.length, 1);
    assert.deepEqual(saved[0].args.profile.game.executableMatchers, [{ executableName: "Diablo IV.exe" }]);
    assert.deepEqual(saved[0].args.profile.displaySettings.gameResolution, { width: 1920, height: 1440 });
    await finishScenario(run, viewport, "add-game");
  }

  const conceptRun = await createScenario(browser, conceptViewport, "populated");
  const conceptFirstView = await assertFirstView(conceptRun.page);
  await conceptRun.page.screenshot({
    path: path.join(artifactDir, "final-concept-first-view-1586x992.png"),
  });
  await finishScenario(conceptRun, conceptViewport, "concept-first-view", {
    firstView: conceptFirstView,
  });

  await writeFile(
    path.join(artifactDir, "final-qa-telemetry.json"),
    `${JSON.stringify(telemetry, null, 2)}\n`,
  );
  console.log(JSON.stringify(telemetry, null, 2));
} finally {
  await browser?.close();
  await previewServer?.close();
}
