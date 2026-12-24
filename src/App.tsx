import { AlertTriangle, Info, RefreshCw } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { toast } from "sonner";

import { AddGameDialog } from "@/components/add-game-dialog";
import { AppErrorDetails } from "@/components/app-error-details";
import { AppShell } from "@/components/app-shell";
import type { AppPage } from "@/components/game-sidebar";
import { StatusBanner } from "@/components/status-banner";
import { TestCountdown } from "@/components/test-countdown";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import {
  getStretchedXApi, normalizeAppError, type AppError, type AppSettings, type AppStatus,
  type AutomationEventPayload, type Display, type GameProfile, type StretchedXApi,
  type TestCountdownPayload,
} from "@/lib/tauri";
import { runsInBackground } from "@/lib/displays";
import { newGameProfile, type NewGame } from "@/lib/new-game";
import { DisplaysPage } from "@/pages/displays-page";
import { GamesPage } from "@/pages/games-page";
import { SettingsPage } from "@/pages/settings-page";

type AppProps = { api?: StretchedXApi };
type ResourceReady = { status: boolean; profiles: boolean; displays: boolean; settings: boolean };

const defaultSettings: AppSettings = {
  schemaVersion: 1,
  startWithOs: false,
  closeToTray: true,
  watcherPollIntervalMs: 500,
};
const emptyReady: ResourceReady = { status: false, profiles: false, displays: false, settings: false };

export function App({ api = getStretchedXApi() }: AppProps) {
  const [page, setPage] = useState<AppPage>("games");
  const [addingGame, setAddingGame] = useState(false);
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [profiles, setProfiles] = useState<GameProfile[]>([]);
  const [profileDrafts, setProfileDrafts] = useState<Record<string, GameProfile>>({});
  const [displays, setDisplays] = useState<Display[]>([]);
  const [settings, setSettings] = useState<AppSettings>(defaultSettings);
  const [settingsDraft, setSettingsDraft] = useState<AppSettings>(defaultSettings);
  const [selectedProfileId, setSelectedProfileId] = useState<string | null>(null);
  const [criticalError, setCriticalError] = useState<AppError | null>(null);
  const [testCountdown, setTestCountdown] = useState<TestCountdownPayload | null>(null);
  const [ready, setReady] = useState<ResourceReady>(emptyReady);
  const [loadError, setLoadError] = useState<AppError | null>(null);
  const [displaysUndetected, setDisplaysUndetected] = useState(false);
  const [reloadVersion, setReloadVersion] = useState(0);
  const loadVersion = useRef(0);
  const operationVersion = useRef(0);
  const settingsDirtyRef = useRef(false);
  const profileBaselines = useRef<GameProfile[]>([]);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | null = null;
    const loadId = ++loadVersion.current;
    const current = () => !cancelled && loadVersion.current === loadId;
    const markReady = (resource: keyof ResourceReady) => {
      if (current()) setReady((state) => ({ ...state, [resource]: true }));
    };
    const setFailure = (error: unknown) => {
      if (current()) setLoadError(normalizeAppError(error));
    };
    const acceptDisplays = (nextDisplays: Display[]) => {
      if (!current()) return;
      setDisplays(nextDisplays);
      setDisplaysUndetected(false);
    };
    const rejectDisplays = (error: unknown) => {
      if (!current()) return;
      const displayError = normalizeAppError(error);
      if (displayError.code === "unsupported_display_enumeration") {
        setDisplays([]);
        setDisplaysUndetected(true);
      } else {
        setLoadError(displayError);
      }
    };
    const refreshOperationalState = async () => {
      const refreshId = ++operationVersion.current;
      const [statusResult, displaysResult] = await Promise.allSettled([
        api.getStatus(), api.listDisplays(),
      ]);
      if (cancelled || operationVersion.current !== refreshId) return;
      if (statusResult.status === "fulfilled") setStatus(statusResult.value);
      else setLoadError(normalizeAppError(statusResult.reason));
      if (displaysResult.status === "fulfilled") {
        setDisplays(displaysResult.value);
        setDisplaysUndetected(false);
      } else {
        const error = normalizeAppError(displaysResult.reason);
        if (error.code === "unsupported_display_enumeration") {
          setDisplays([]);
          setDisplaysUndetected(true);
        } else setLoadError(error);
      }
    };
    const handleAutomation = (event: AutomationEventPayload) => {
      if (event.type === "apply_failed" || event.type === "critical") {
        setCriticalError(event.error);
        return;
      }
      void refreshOperationalState();
    };

    const statusRequest = api.getStatus();
    const profilesRequest = api.listProfiles();
    const displaysRequest = api.listDisplays();
    const settingsRequest = api.getSettings();

    void statusRequest.then((next) => current() && setStatus(next)).catch(setFailure).finally(() => markReady("status"));
    void profilesRequest.then((next) => {
      if (!current()) return;
      const previousBaselines = profileBaselines.current;
      setProfiles(next);
      profileBaselines.current = structuredClone(next);
      setProfileDrafts((drafts) => Object.fromEntries(next.map((profile) => [
        profile.id,
        (() => {
          const existing = drafts[profile.id];
          const previous = previousBaselines.find((candidate) => candidate.id === profile.id);
          return !existing || (previous && JSON.stringify(existing) === JSON.stringify(previous))
            ? structuredClone(profile)
            : existing;
        })(),
      ])));
      setSelectedProfileId((selected) => selected && next.some((profile) => profile.id === selected)
        ? selected : next[0]?.id ?? null);
    }).catch(setFailure).finally(() => markReady("profiles"));
    void displaysRequest.then(acceptDisplays).catch(rejectDisplays).finally(() => markReady("displays"));
    void settingsRequest.then((next) => {
      if (!current()) return;
      setSettings(next);
      if (!settingsDirtyRef.current) setSettingsDraft(structuredClone(next));
    }).catch(setFailure).finally(() => markReady("settings"));
    void api.listen({
      onStatus: (next) => {
        setStatus(next);
        if (next.testSecondsRemaining === null) setTestCountdown(null);
      },
      onAutomation: handleAutomation,
      onTestCountdown: setTestCountdown,
      onCritical: setCriticalError,
    }).then((cleanup) => {
      if (cancelled) cleanup();
      else unlisten = cleanup;
    }).catch(setFailure);

    return () => {
      cancelled = true;
      loadVersion.current += 1;
      operationVersion.current += 1;
      unlisten?.();
    };
  }, [api, reloadVersion]);

  const selectedProfile = profiles.find((profile) => profile.id === selectedProfileId) ?? null;
  const selectedDraft = selectedProfileId ? profileDrafts[selectedProfileId] ?? null : null;
  const canRestore = Boolean(status?.capabilities.snapshotRestoration && status.capabilities.physicalSwitching);
  const canAddGame = status !== null && ready.profiles && ready.displays;

  const restoreDesktop = async () => {
    if (!canRestore) throw {
      category: "unsupported", code: "unsupported_snapshot_restoration",
      message: `${status?.backend.name ?? "This backend"} does not manage a physical desktop state.`,
      platformCode: null,
    } satisfies AppError;
    try {
      await api.restoreDesktop();
      setCriticalError(null);
      setTestCountdown(null);
      toast.success("Desktop restored.");
    } catch (error) {
      const normalized = normalizeAppError(error);
      setCriticalError(normalized);
      throw normalized;
    }
  };
  const setAutomationPaused = async (paused: boolean) => {
    try {
      await api.setAutomationPaused(paused);
    } catch (error) {
      toast.error(normalizeAppError(error).message);
    }
  };
  const saveProfile = async (profile: GameProfile) => {
    await api.saveProfile(profile);
    const copy = structuredClone(profile);
    setProfiles((current) => current.map((item) => item.id === profile.id ? copy : item));
    profileBaselines.current = profileBaselines.current.map((item) => item.id === profile.id ? structuredClone(copy) : item);
    setProfileDrafts((current) => ({ ...current, [profile.id]: structuredClone(copy) }));
  };
  const deleteProfile = async (profileId: string) => {
    await api.deleteProfile(profileId);
    const next = profiles.filter((profile) => profile.id !== profileId);
    setProfiles(next);
    profileBaselines.current = structuredClone(next);
    setProfileDrafts((current) => Object.fromEntries(
      Object.entries(current).filter(([id]) => id !== profileId),
    ));
    setSelectedProfileId(next[0]?.id ?? null);
    toast.success("Profile deleted.");
  };
  const testProfile = async (profileId: string) => {
    await api.testProfile(profileId);
    setTestCountdown((current) => current ?? { profileId, secondsRemaining: 15 });
  };
  const openProfile = (profileId: string) => {
    setSelectedProfileId(profileId);
    setPage("games");
    setAddingGame(false);
  };
  const addGame = async (game: NewGame) => {
    if (!status) return;
    const profile = newGameProfile(game, status, displays);
    await api.saveProfile(profile);
    setProfiles((current) => [...current, profile]);
    profileBaselines.current = [...profileBaselines.current, structuredClone(profile)];
    setProfileDrafts((current) => ({ ...current, [profile.id]: structuredClone(profile) }));
    openProfile(profile.id);
    toast.success(`${profile.game.name} added.`);
  };
  const browseForProgram = async (profile: GameProfile) => {
    const { steamAppId } = profile.game;
    const installed = steamAppId === null ? undefined
      : (await api.findGames()).steam.find((game) => game.appId === steamAppId);
    return api.chooseProgram(installed?.installDir ?? null);
  };
  const saveSettings = async (next: AppSettings) => {
    await api.saveSettings(next);
    setSettings(structuredClone(next));
    setSettingsDraft(structuredClone(next));
    settingsDirtyRef.current = false;
  };

  const pageContent = (() => {
    switch (page) {
      case "displays":
        return ready.status && ready.profiles && ready.displays && status
          ? <DisplaysPage
              status={status} displays={displays} profiles={profiles}
              onRestore={restoreDesktop} onTest={testProfile}
            />
          : <div className="page-loading" aria-label="Loading displays" />;
      case "settings":
        return ready.settings && ready.status
          ? <SettingsPage
              runsInBackground={status === null || runsInBackground(status)}
              settings={settings} draft={settingsDraft}
              onDraftChange={(next) => {
                const dirty = JSON.stringify(next) !== JSON.stringify(settings);
                setSettingsDraft(next);
                settingsDirtyRef.current = dirty;
              }}
              onSave={saveSettings}
            />
          : <div className="page-loading" aria-label="Loading settings" />;
      case "games":
        return <GamesPage
          loading={!ready.status || !ready.profiles}
          profiles={profiles} selectedProfile={selectedProfile} selectedDraft={selectedDraft}
          displays={displays} status={status} onAddGame={canAddGame ? () => setAddingGame(true) : null}
          onDraftChange={(next) => setProfileDrafts((current) => ({ ...current, [next.id]: next }))}
          onSave={saveProfile} onDelete={deleteProfile}
          onApply={(profileId) => api.applyProfile(profileId)} onTest={testProfile}
          onGamescopeLaunchOptions={(displaySettings) => api.gamescopeLaunchOptions(displaySettings)}
          onLaunchSteamGame={(appId) => api.launchSteamGame(appId)}
          onBrowseForProgram={browseForProgram}
        />;
    }
  })();

  return (
    <TooltipProvider>
      <AppShell
        page={page} profiles={profiles} selectedProfileId={selectedProfileId}
        onPageChange={setPage} onProfileChange={openProfile}
        onAddGame={canAddGame ? () => setAddingGame(true) : null}
        onRestore={restoreDesktop} canRestore={canRestore}
      >
        <div className="main-scroll">
          <StatusBanner status={status} criticalError={criticalError} onRestore={restoreDesktop} onPausedChange={setAutomationPaused} canRestore={canRestore} />
          {displaysUndetected && status?.capabilities.launchWrapping ? <Alert><Info aria-hidden="true" /><AlertTitle>Monitor not detected</AlertTitle><AlertDescription>Choose your monitor&apos;s resolution and refresh rate in each profile.</AlertDescription></Alert> : null}
          {loadError ? (
            <Alert variant="destructive" className="load-error">
              <AlertTriangle aria-hidden="true" /><AlertTitle>Stretched X could not load</AlertTitle>
              <AlertDescription><AppErrorDetails error={loadError} /></AlertDescription>
              <Button
                variant="outline" size="sm"
                onClick={() => { setReady(emptyReady); setLoadError(null); setReloadVersion((version) => version + 1); }}
              ><RefreshCw data-icon="inline-start" /> Try again</Button>
            </Alert>
          ) : null}
          {pageContent}
        </div>
      </AppShell>
      {addingGame && status ? (
        <AddGameDialog
          api={api} status={status} displays={displays} profiles={profiles}
          onAdd={addGame} onOpenProfile={openProfile} onClose={() => setAddingGame(false)}
        />
      ) : null}
      {testCountdown ? (
        <TestCountdown
          secondsRemaining={testCountdown.secondsRemaining}
          onKeep={async () => { await api.keepTest(); setTestCountdown(null); }}
          onRevert={async () => { await api.revertTest(); setTestCountdown(null); }}
        />
      ) : null}
      <Toaster theme="dark" position="bottom-right" />
    </TooltipProvider>
  );
}
