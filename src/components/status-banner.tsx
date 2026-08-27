import { Circle, CircleHelp, RotateCcw, ShieldCheck, TriangleAlert } from "lucide-react";

import { Alert, AlertAction, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import type { AppError, AppStatus } from "@/lib/tauri";

type StatusBannerProps = {
  status: AppStatus | null;
  criticalError: AppError | null;
  onRestore: () => Promise<void>;
};

const technicalDetails = (error: AppError) => {
  const platform = error.platformCode === null ? "" : ` · ${error.platformCode}`;
  return `${error.code}${platform}`;
};

export function StatusBanner({
  status,
  criticalError,
  onRestore,
}: StatusBannerProps) {
  const recovery = status?.recovery;
  const recoveryError = recovery?.state === "failed" ? recovery.error : null;
  const error = criticalError ?? recoveryError;
  const recoveryNeedsAttention =
    recovery?.state === "pending" || recovery?.state === "active";

  return (
    <div className="status-region">
      <div className="status-line" aria-label="Application status">
        <span className="status-automation">
          <Circle aria-hidden="true" data-active={!status?.automationPaused} />
          {status?.automationPaused ? "Automation paused" : "Automation active"}
        </span>
        <span className="status-divider" aria-hidden="true" />
        <span>
          Capability: <strong>{status?.backend.name ?? "Backend unavailable"}</strong>
        </span>
        <CircleHelp aria-label="Backend capability details" />
      </div>

      {error ? (
        <Alert variant="destructive">
          <TriangleAlert aria-hidden="true" />
          <AlertTitle>Recovery &amp; safety</AlertTitle>
          <AlertDescription>
            <p>{error.message}</p>
            <p className="technical-details">{technicalDetails(error)}</p>
          </AlertDescription>
          <AlertAction>
            <Button variant="outline" size="sm" onClick={() => void onRestore()}>
              <RotateCcw data-icon="inline-start" />
              Reset now
            </Button>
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
            <Button variant="outline" size="sm" onClick={() => void onRestore()}>
              <RotateCcw data-icon="inline-start" />
              Reset now
            </Button>
          </AlertAction>
        </Alert>
      ) : null}
    </div>
  );
}
