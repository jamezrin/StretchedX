import { Check, Compass, Plus, RefreshCw } from "lucide-react";
import { useState } from "react";

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { AppErrorDetails } from "@/components/app-error-details";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardAction,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty";
import { Spinner } from "@/components/ui/spinner";
import {
  normalizeAppError,
  type AppError,
  type GameProfile,
  type GameResXApi,
  type SteamGame,
} from "@/lib/tauri";

type DiscoverPageProps = {
  api: GameResXApi;
  profiles: GameProfile[];
  creationError: AppError | null;
  onCreate: (game: SteamGame) => Promise<void>;
};

const steamLibrary = (game: SteamGame) => {
  const fromManifest = game.manifestPath.replace(
    /[/\\]steamapps[/\\]appmanifest_[^/\\]+\.acf$/i,
    "",
  );
  if (fromManifest !== game.manifestPath) return fromManifest;
  const separator = Math.max(game.installDir.lastIndexOf("/"), game.installDir.lastIndexOf("\\"));
  return separator >= 0 ? game.installDir.slice(0, separator) : game.installDir;
};

export function DiscoverPage({ api, profiles, creationError, onCreate }: DiscoverPageProps) {
  const [games, setGames] = useState<SteamGame[]>([]);
  const [hasScanned, setHasScanned] = useState(false);
  const [loading, setLoading] = useState(false);
  const [creating, setCreating] = useState<number | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const groupedLibraries = new Map<string, SteamGame[]>();
  for (const game of games) {
    const library = steamLibrary(game);
    groupedLibraries.set(library, [...(groupedLibraries.get(library) ?? []), game]);
  }
  const libraries = [...groupedLibraries.entries()];

  const scan = async () => {
    setLoading(true);
    setError(null);
    try {
      setGames(await api.discoverSteam());
      setHasScanned(true);
    } catch (scanError) {
      setError(normalizeAppError(scanError));
    } finally {
      setLoading(false);
    }
  };

  return (
    <section className="standard-page" aria-labelledby="discover-heading">
      <header className="page-header">
        <div>
          <h1 id="discover-heading">Discover Steam games</h1>
          <p>Scan local Steam libraries and create a display profile.</p>
        </div>
        <Button onClick={() => void scan()} disabled={loading} aria-describedby={loading ? "steam-scan-pending-help" : undefined}>
          {loading ? (
            <Spinner data-icon="inline-start" />
          ) : (
            <RefreshCw data-icon="inline-start" />
          )}
          Scan Steam
        </Button>
        <p id="steam-scan-pending-help" className="sr-only">Wait while Steam libraries are being scanned.</p>
      </header>

      {error ? (
        <Alert variant="destructive">
          <Compass aria-hidden="true" />
          <AlertTitle>Steam discovery failed</AlertTitle>
          <AlertDescription><AppErrorDetails error={error} /></AlertDescription>
        </Alert>
      ) : null}
      {creationError ? (
        <Alert id="profile-creation-unavailable" variant="destructive">
          <Compass aria-hidden="true" />
          <AlertTitle>Profile creation unavailable</AlertTitle>
          <AlertDescription><AppErrorDetails error={creationError} /></AlertDescription>
        </Alert>
      ) : null}

      {hasScanned && games.length === 0 ? (
        <Empty>
          <EmptyHeader>
            <EmptyMedia variant="icon"><Compass /></EmptyMedia>
            <EmptyTitle>No Steam games found</EmptyTitle>
            <EmptyDescription>
              Check that Steam is installed and at least one library is available.
            </EmptyDescription>
          </EmptyHeader>
          <EmptyContent>
            <Button variant="outline" onClick={() => void scan()}>Try again</Button>
          </EmptyContent>
        </Empty>
      ) : (
        <div className="steam-library-list">
          {libraries.map(([library, libraryGames]) => (
            <section className="steam-library" key={library}>
              <h2>{`Steam library · ${library}`}</h2>
              <div className="card-list">
                {libraryGames.map((game) => {
                  const configured = profiles.some(
                    (profile) => profile.game.steamAppId === game.appId,
                  );
                  return (
                    <Card key={game.appId} size="sm">
                      <CardHeader>
                        <CardTitle>{game.name}</CardTitle>
                        <CardDescription>Steam App {game.appId}</CardDescription>
                        <CardAction>
                          <Badge variant={configured ? "secondary" : "outline"}>
                            {configured ? "Already configured" : "Installed"}
                          </Badge>
                        </CardAction>
                      </CardHeader>
                      <CardContent>
                        <p className="path-text">{game.installDir}</p>
                        <p className="path-text">{game.manifestPath}</p>
                      </CardContent>
                      <CardFooter>
                        <Button
                          variant={configured ? "secondary" : "default"}
                          disabled={configured || creating !== null || creationError !== null}
                          aria-describedby={creationError ? "profile-creation-unavailable"
                            : configured || creating !== null ? `steam-action-help-${game.appId}` : undefined}
                          onClick={() => {
                            setCreating(game.appId);
                            setError(null);
                            void onCreate(game)
                              .catch((createError) => setError(normalizeAppError(createError)))
                              .finally(() => setCreating(null));
                          }}
                        >
                          {configured ? (
                            <Check data-icon="inline-start" />
                          ) : creating === game.appId ? (
                            <Spinner data-icon="inline-start" />
                          ) : (
                            <Plus data-icon="inline-start" />
                          )}
                          {configured ? "Already configured" : "Create profile"}
                        </Button>
                        {configured || creating !== null ? (
                          <p id={`steam-action-help-${game.appId}`} className="sr-only">
                            {configured ? "This Steam installation already has a profile." : "Wait while another profile is being created."}
                          </p>
                        ) : null}
                      </CardFooter>
                    </Card>
                  );
                })}
              </div>
            </section>
          ))}
        </div>
      )}
    </section>
  );
}
