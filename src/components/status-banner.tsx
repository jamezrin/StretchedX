import {
  Circle, CircleHelp, Pause, Play, RotateCcw, ShieldCheck, TriangleAlert,
} from "lucide-react";

import { Alert, AlertAction, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { AppErrorDetails } from "@/components/app-error-details";
import { Button } from "@/components/ui/button";
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip";
import { runsInBackground } from "@/lib/displays";
import type { AppError, AppStatus } from "@/lib/tauri";

type StatusBannerProps = {
  status: AppStatus | null;
  criticalError: AppError | null;
  onRestore: () => Promise<void>;
  onPausedChange: (paused: boolean) => Promise<void>;
  canRestore: boolean;
};

const activityLabel = (status: AppStatus | null) => {
  if (!status) return "Loading status";
  if (runsInBackground(status)) return status.automationPaused ? "Automation paused" : "Automation active";
  return status.capabilities.launchWrapping
    ? "Games start through Steam launch options"
    : "Display changes are unavailable";
};

export function StatusBanner({
  status,
  criticalError,
  onRestore,
  onPausedChange,
  canRestore,
}: StatusBannerProps) {
  const automated = status !== null && runsInBackground(status);
  const paused = status?.automationPaused ?? false;
  const resumeBlocked = automated && paused && !status.canResumeAutomation;
  const recovery = status?.recovery;
  const recoveryError = recovery?.state === "failed" ? recovery.error : null;
  const error = criticalError ?? recoveryError ?? status?.startupErrors?.[0] ?? null;
  const recoveryNeedsAttention =
    recovery?.state === "pending" || recovery?.state === "active";

  return (
    <div className="status-region">
      <div className="status-line" aria-label="Application status">
        <span className="status-automation">
          <Circle aria-hidden="true" data-active={automated ? !paused : undefined} />
          {activityLabel(status)}
        </span>
        {automated ? (
          <Button
            variant="ghost" size="sm" disabled={resumeBlocked}
            aria-describedby={resumeBlocked ? "resume-blocked-help" : undefined}
            onClick={() => void onPausedChange(!paused)}
          >
            {paused ? <Play data-icon="inline-start" /> : <Pause data-icon="inline-start" />}
            {paused ? "Resume automation" : "Pause automation"}
          </Button>
        ) : null}
        {resumeBlocked ? <span id="resume-blocked-help">Restore the desktop before resuming automation.</span> : null}
        <span className="status-divider" aria-hidden="true" />
        <span>
          Capability: <strong>{status?.backend.name ?? "Backend unavailable"}</strong>
        </span>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button variant="ghost" size="icon-sm" aria-label="Backend capability details"><CircleHelp /></Button>
          </TooltipTrigger>
          <TooltipContent>
            {status ? `${status.backend.name}: ${Object.values(status.capabilities).filter(Boolean).length} of ${Object.keys(status.capabilities).length} capabilities available.` : "Backend capabilities are loading."}
          </TooltipContent>
        </Tooltip>
      </div>

      {error ? (
        <Alert variant="destructive">
          <TriangleAlert aria-hidden="true" />
          <AlertTitle>Recovery &amp; safety</AlertTitle>
          <AlertDescription><AppErrorDetails error={error} /></AlertDescription>
          <AlertAction>
            <Button
              variant="outline" size="sm" disabled={!canRestore}
              aria-describedby={!canRestore ? "status-restore-unavailable" : undefined}
              onClick={() => void onRestore().catch(() => undefined)}
            >
              <RotateCcw data-icon="inline-start" />
              Reset now
            </Button>
            {!canRestore ? <span id="status-restore-unavailable" className="sr-only">Physical desktop restoration is unavailable on this backend.</span> : null}
          </AlertAction>
        </Alert>
      ) : recoveryNeedsAttention &&
        (recovery.state === "pending" || recovery.state === "active") ? (
        <Alert>
          <ShieldCheck aria-hidden="true" />
          <AlertTitle>Recovery &amp; safety</AlertTitle>
          <AlertDescription>
            {recovery.state === "pending"
              ? `A saved desktop state is waiting to be restored: ${recovery.summary}`
              : `A display change is active: ${recovery.summary}`}
          </AlertDescription>
          <AlertAction>
            <Button variant="outline" size="sm" onClick={() => void onRestore().catch(() => undefined)}>
              <RotateCcw data-icon="inline-start" />
              Reset now
            </Button>
          </AlertAction>
        </Alert>
      ) : null}
    </div>
  );
}
