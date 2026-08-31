import { AlertTriangle, Check, Info, Monitor, RotateCcw, X } from "lucide-react";
import { useState } from "react";

import { AppErrorDetails } from "@/components/app-error-details";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardFooter,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty";
import {
  Select, SelectContent, SelectItem, SelectTrigger, SelectValue,
} from "@/components/ui/select";
import {
  normalizeAppError, type AppError, type AppStatus, type Display, type GameProfile,
} from "@/lib/tauri";

type DisplaysPageProps = {
  status: AppStatus;
  displays: Display[];
  profiles: GameProfile[];
  onRestore: () => Promise<void>;
  onTest: (profileId: string) => Promise<void>;
};

const capabilityLabels: Array<
  [keyof AppStatus["capabilities"], string]
> = [
  ["gameResolution", "Game resolution"],
  ["outputResolution", "Output resolution"],
  ["refreshRate", "Refresh rate"],
  ["physicalSwitching", "Physical switching"],
  ["snapshotRestoration", "Safe restoration"],
  ["launchWrapping", "Launch wrapping"],
];

const formatMode = (display: Display) => {
  const { resolution, refreshRateMillihertz } = display.currentMode;
  return `${resolution.width} × ${resolution.height} · ${refreshRateMillihertz / 1000} Hz`;
};

export function DisplaysPage({
  status, displays, profiles, onRestore, onTest,
}: DisplaysPageProps) {
  const [requestedProfileId, setRequestedProfileId] = useState<string | null>(null);
  const [testPending, setTestPending] = useState(false);
  const [testError, setTestError] = useState<AppError | null>(null);
  const selectedProfileId = profiles.some((profile) => profile.id === requestedProfileId)
    ? requestedProfileId
    : profiles[0]?.id ?? null;
  const physicalSwitching = status.capabilities.physicalSwitching;
  const safeRestoration = status.capabilities.snapshotRestoration;
  const canTest = physicalSwitching && safeRestoration && selectedProfileId !== null;

  const testSelectedProfile = async () => {
    if (!canTest || testPending || selectedProfileId === null) return;
    setTestPending(true);
    setTestError(null);
    try {
      await onTest(selectedProfileId);
    } catch (error) {
      setTestError(normalizeAppError(error));
    } finally {
      setTestPending(false);
    }
  };

  return (
    <section className="standard-page" aria-labelledby="displays-heading">
      <header className="page-header">
        <div>
          <h1 id="displays-heading">Display capabilities</h1>
          <p>{status.backend.name}</p>
        </div>
        {status.capabilities.physicalSwitching && status.capabilities.snapshotRestoration ? (
          <Button variant="outline" onClick={() => void onRestore().catch(() => undefined)}>
            <RotateCcw data-icon="inline-start" /> Restore desktop
          </Button>
        ) : null}
      </header>

      <div className="capability-grid" aria-label="Backend capabilities">
        {capabilityLabels.map(([key, label]) => {
          const supported = status.capabilities[key];
          return (
            <div key={key}>
              {supported ? <Check aria-hidden="true" /> : <X aria-hidden="true" />}
              <span>{label}</span>
              <Badge variant={supported ? "secondary" : "outline"}>
                {supported ? "Supported" : "Unavailable"}
              </Badge>
            </div>
          );
        })}
      </div>

      {!physicalSwitching ? (
        <Alert>
          <Info aria-hidden="true" />
          <AlertTitle>Launch-only profile testing</AlertTitle>
          <AlertDescription>
            Physical profile testing is unavailable on {status.backend.name}. Generate and run
            launch options from Games instead; Gamescope wraps the game and never changes the
            physical desktop mode.
          </AlertDescription>
        </Alert>
      ) : (
        <Card className="display-test-card">
          <CardHeader>
            <CardTitle>Safe profile test</CardTitle>
            <CardDescription>
              Preview a saved profile before relying on automatic switching.
            </CardDescription>
          </CardHeader>
          <CardContent>
            <p id="display-test-help" className="display-test-help">
              The selected profile applies immediately and auto-reverts after 15 seconds unless
              you choose Keep. GameResX captures the current desktop state first.
            </p>
            {!safeRestoration ? (
              <p className="capability-help">
                {status.backend.name} cannot safely test physical profiles because snapshot
                restoration is unavailable.
              </p>
            ) : profiles.length === 0 ? (
              <p className="capability-help">Create a profile before testing a display mode.</p>
            ) : null}
            <div className="display-test-controls">
              {profiles.length > 0 ? (
                <div>
                  <label htmlFor="display-test-profile">Profile</label>
                  <Select
                    value={selectedProfileId ?? undefined}
                    onValueChange={setRequestedProfileId}
                    disabled={!safeRestoration || testPending}
                  >
                    <SelectTrigger
                      id="display-test-profile"
                      aria-label="Profile"
                      aria-describedby="display-test-help"
                    >
                      <SelectValue placeholder="Select a profile" />
                    </SelectTrigger>
                    <SelectContent>
                      {profiles.map((profile) => (
                        <SelectItem key={profile.id} value={profile.id}>
                          {profile.game.name}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </div>
              ) : null}
              <Button
                onClick={() => void testSelectedProfile()}
                disabled={!canTest || testPending}
                aria-describedby="display-test-help"
                aria-busy={testPending}
              >
                {testPending ? "Testing profile…" : "Test profile"}
              </Button>
            </div>
            {testError ? (
              <Alert variant="destructive">
                <AlertTriangle aria-hidden="true" />
                <AlertTitle>Profile test failed</AlertTitle>
                <AlertDescription><AppErrorDetails error={testError} /></AlertDescription>
              </Alert>
            ) : null}
          </CardContent>
        </Card>
      )}

      <h2>Connected displays</h2>
      {displays.length === 0 ? (
        <Empty>
          <EmptyHeader>
            <EmptyMedia variant="icon"><Monitor /></EmptyMedia>
            <EmptyTitle>{status.capabilities.physicalSwitching ? "No displays found" : "Physical displays are not used"}</EmptyTitle>
            <EmptyDescription>
              {status.capabilities.physicalSwitching
                ? "Connect a display, then reopen GameResX to inspect its modes."
                : `${status.backend.name} applies settings around the game launch and does not enumerate or restore physical monitors.`}
            </EmptyDescription>
          </EmptyHeader>
        </Empty>
      ) : (
        <div className="card-list display-cards">
          {displays.map((display) => (
            <Card key={display.id}>
              <CardHeader>
                <div className="display-icon" aria-hidden="true"><Monitor /></div>
                <CardTitle>{display.name}</CardTitle>
                <CardDescription>{display.id}</CardDescription>
              </CardHeader>
              <CardContent>
                <dl className="detail-list">
                  <div><dt>Current mode</dt><dd>{formatMode(display)}</dd></div>
                  <div><dt>Available modes</dt><dd>{display.availableModes.length}</dd></div>
                </dl>
                <ul className="mode-list" aria-label={`${display.name} available modes`}>
                  {display.availableModes.map((mode) => (
                    <li key={`${mode.resolution.width}x${mode.resolution.height}-${mode.refreshRateMillihertz}`}>
                      {mode.resolution.width} × {mode.resolution.height} · {mode.refreshRateMillihertz / 1000} Hz
                    </li>
                  ))}
                </ul>
              </CardContent>
              {display.primary ? (
                <CardFooter><Badge variant="secondary">Primary</Badge></CardFooter>
              ) : null}
            </Card>
          ))}
        </div>
      )}
    </section>
  );
}
