import { AlertTriangle, RefreshCw } from "lucide-react";
import { useEffect, useState } from "react";
import { toast } from "sonner";

import { AppShell } from "@/components/app-shell";
import type { AppPage } from "@/components/game-sidebar";
import { StatusBanner } from "@/components/status-banner";
import { TestCountdown } from "@/components/test-countdown";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Toaster } from "@/components/ui/sonner";
import { TooltipProvider } from "@/components/ui/tooltip";
import {
  getGameResXApi,
  normalizeAppError,
  type AppError,
  type AppSettings,
  type AppStatus,
  type Display,
  type GameProfile,
  type GameResXApi,
  type SteamGame,
  type TestCountdownPayload,
} from "@/lib/tauri";
import { DiscoverPage } from "@/pages/discover-page";
import { DisplaysPage } from "@/pages/displays-page";
import { GamesPage } from "@/pages/games-page";
import { SettingsPage } from "@/pages/settings-page";

type AppProps = {
  api?: GameResXApi;
};

const defaultSettings: AppSettings = {
  startWithOs: false,
  closeToTray: true,
  watcherPollIntervalMs: 500,
};

const newId = (prefix: string) =>
  typeof crypto.randomUUID === "function"
    ? crypto.randomUUID()
    : `${prefix}-${Date.now()}`;

export function App({ api = getGameResXApi() }: AppProps) {
  const [page, setPage] = useState<AppPage>("games");
  const [status, setStatus] = useState<AppStatus | null>(null);
  const [profiles, setProfiles] = useState<GameProfile[]>([]);
  const [displays, setDisplays] = useState<Display[]>([]);
  const [settings, setSettings] = useState<AppSettings>(defaultSettings);
  const [selectedProfileId, setSelectedProfileId] = useState<string | null>(null);
  const [criticalError, setCriticalError] = useState<AppError | null>(null);
  const [testCountdown, setTestCountdown] =
    useState<TestCountdownPayload | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadVersion, setReloadVersion] = useState(0);

  useEffect(() => {
    let cancelled = false;
    const statusRequest = api.getStatus();
    const profilesRequest = api.listProfiles();
    const displaysRequest = api.listDisplays();
    const settingsRequest = api.getSettings();
    const unlistenRequest = api.listen({
      onStatus: (nextStatus) => {
        setStatus(nextStatus);
        if (nextStatus.testSecondsRemaining === null) setTestCountdown(null);
      },
      onAutomation: () => undefined,
      onTestCountdown: setTestCountdown,
      onCritical: setCriticalError,
    });

    void Promise.all([
      statusRequest,
      profilesRequest,
      displaysRequest,
      settingsRequest,
    ])
      .then(([nextStatus, nextProfiles, nextDisplays, nextSettings]) => {
        if (cancelled) return;
        setStatus(nextStatus);
        setProfiles(nextProfiles);
        setDisplays(nextDisplays);
        setSettings(nextSettings);
        setSelectedProfileId((current) =>
          current && nextProfiles.some((profile) => profile.id === current)
            ? current
            : (nextProfiles[0]?.id ?? null),
        );
      })
      .catch((error) => {
        if (!cancelled) setLoadError(normalizeAppError(error).message);
      })
      .finally(() => {
        if (!cancelled) setLoading(false);
      });

    return () => {
      cancelled = true;
      void unlistenRequest.then((unlisten) => unlisten());
    };
  }, [api, reloadVersion]);

  const selectedProfile =
    profiles.find((profile) => profile.id === selectedProfileId) ?? null;

  const restoreDesktop = async () => {
    try {
      await api.restoreDesktop();
      setCriticalError(null);
      setTestCountdown(null);
      toast.success("Desktop restored.");
    } catch (error) {
      setCriticalError(normalizeAppError(error));
    }
  };

  const saveProfile = async (profile: GameProfile) => {
    await api.saveProfile(profile);
    setProfiles((current) =>
      current.map((item) => (item.id === profile.id ? structuredClone(profile) : item)),
    );
  };

  const deleteProfile = async (profileId: string) => {
    await api.deleteProfile(profileId);
    setProfiles((current) => {
      const next = current.filter((profile) => profile.id !== profileId);
      setSelectedProfileId(next[0]?.id ?? null);
      return next;
    });
    toast.success("Profile deleted.");
  };

  const testProfile = async (profileId: string) => {
    await api.testProfile(profileId);
    setTestCountdown((current) => current ?? { profileId, secondsRemaining: 15 });
  };

  const createSteamProfile = async (game: SteamGame) => {
    const nativeResolution = displays[0]?.currentMode.resolution ?? {
      width: 1920,
      height: 1080,
    };
    const profile: GameProfile = {
      schemaVersion: 1,
      id: newId("profile"),
      game: {
        id: newId("game"),
        name: game.name,
        steamAppId: game.appId,
        executableMatchers: [],
        artwork: null,
      },
      targetDisplayId: displays[0]?.id ?? "",
      displaySettings: {
        gameResolution: { ...nativeResolution },
        outputResolution: { ...nativeResolution },
        refreshRateMillihertz:
          displays[0]?.currentMode.refreshRateMillihertz ?? null,
        scalingMode: "native",
        fullscreen: true,
      },
      automationRules: {
        applyOnProcessStart: true,
        restoreOnFinalProcessExit: true,
      },
      enabled: true,
    };
    await api.saveProfile(profile);
    setProfiles((current) => [...current, profile]);
    setSelectedProfileId(profile.id);
    setPage("games");
    toast.success("Profile created.");
  };

  const saveSettings = async (nextSettings: AppSettings) => {
    await api.saveSettings(nextSettings);
    setSettings(structuredClone(nextSettings));
  };

  const pageContent = (() => {
    switch (page) {
      case "discover":
        return (
          <DiscoverPage
            api={api}
            profiles={profiles}
            onCreate={createSteamProfile}
          />
        );
      case "displays":
        return status ? (
          <DisplaysPage
            status={status}
            displays={displays}
            onRestore={restoreDesktop}
          />
        ) : null;
      case "settings":
        return <SettingsPage settings={settings} onSave={saveSettings} />;
      case "games":
        return (
          <GamesPage
            loading={loading}
            profiles={profiles}
            selectedProfile={selectedProfile}
            displays={displays}
            status={status}
            onDiscover={() => setPage("discover")}
            onSave={saveProfile}
            onDelete={deleteProfile}
            onApply={(profileId) => api.applyProfile(profileId)}
            onTest={testProfile}
          />
        );
    }
  })();

  return (
    <TooltipProvider>
      <AppShell
        page={page}
        profiles={profiles}
        selectedProfileId={selectedProfileId}
        onPageChange={setPage}
        onProfileChange={setSelectedProfileId}
        onRestore={restoreDesktop}
      >
        <div className="main-scroll">
          <StatusBanner
            status={status}
            criticalError={criticalError}
            onRestore={restoreDesktop}
          />
          {loadError ? (
            <Alert variant="destructive" className="load-error">
              <AlertTriangle aria-hidden="true" />
              <AlertTitle>GameResX could not load</AlertTitle>
              <AlertDescription>{loadError}</AlertDescription>
              <Button
                variant="outline"
                size="sm"
                onClick={() => {
                  setLoading(true);
                  setLoadError(null);
                  setReloadVersion((version) => version + 1);
                }}
              >
                <RefreshCw data-icon="inline-start" />
                Try again
              </Button>
            </Alert>
          ) : null}
          {pageContent}
        </div>
      </AppShell>
      {testCountdown ? (
        <TestCountdown
          secondsRemaining={testCountdown.secondsRemaining}
          onKeep={async () => {
            await api.keepTest();
            setTestCountdown(null);
          }}
          onRevert={async () => {
            await api.revertTest();
            setTestCountdown(null);
          }}
        />
      ) : null}
      <Toaster theme="dark" position="bottom-right" />
    </TooltipProvider>
  );
}
