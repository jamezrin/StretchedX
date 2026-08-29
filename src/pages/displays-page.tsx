import { Check, Monitor, RotateCcw, X } from "lucide-react";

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
import type { AppStatus, Display } from "@/lib/tauri";

type DisplaysPageProps = {
  status: AppStatus;
  displays: Display[];
  onRestore: () => Promise<void>;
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

export function DisplaysPage({ status, displays, onRestore }: DisplaysPageProps) {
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
