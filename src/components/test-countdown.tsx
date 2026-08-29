import { Check, RotateCcw, TimerReset } from "lucide-react";
import { useState } from "react";

import { AppErrorDetails } from "@/components/app-error-details";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Progress } from "@/components/ui/progress";
import { Spinner } from "@/components/ui/spinner";
import { normalizeAppError, type AppError } from "@/lib/tauri";

type TestCountdownProps = {
  secondsRemaining: number;
  onKeep: () => Promise<void>;
  onRevert: () => Promise<void>;
};

export function TestCountdown({
  secondsRemaining,
  onKeep,
  onRevert,
}: TestCountdownProps) {
  const [pending, setPending] = useState<"keep" | "revert" | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const act = async (name: "keep" | "revert", action: () => Promise<void>) => {
    setPending(name);
    setError(null);
    try {
      await action();
    } catch (actionError) {
      setError(normalizeAppError(actionError));
    } finally {
      setPending(null);
    }
  };
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : void act("revert", onRevert))}>
      <DialogContent showCloseButton={false}>
        <DialogHeader>
          <div className="dialog-icon" aria-hidden="true">
            <TimerReset />
          </div>
          <DialogTitle>Testing display profile</DialogTitle>
          <DialogDescription>
            Reverting automatically in <strong role="timer" aria-live="polite">{secondsRemaining} seconds</strong>.
            Keep the display only if everything is readable.
          </DialogDescription>
        </DialogHeader>
        <Progress
          value={(secondsRemaining / 15) * 100}
          aria-label="Test time remaining"
          aria-valuetext={`${secondsRemaining} seconds remaining`}
        />
        {error ? <Alert variant="destructive"><TimerReset aria-hidden="true" /><AlertTitle>Test action failed</AlertTitle><AlertDescription><AppErrorDetails error={error} /></AlertDescription></Alert> : null}
        <DialogFooter>
          <Button variant="outline" onClick={() => void act("revert", onRevert)} autoFocus disabled={pending !== null} aria-describedby={pending ? "test-action-pending-help" : undefined}>
            {pending === "revert" ? <Spinner data-icon="inline-start" /> : <RotateCcw data-icon="inline-start" />}
            Revert now
          </Button>
          <Button onClick={() => void act("keep", onKeep)} disabled={pending !== null} aria-describedby={pending ? "test-action-pending-help" : undefined}>
            {pending === "keep" ? <Spinner data-icon="inline-start" /> : <Check data-icon="inline-start" />}
            Keep changes
          </Button>
        </DialogFooter>
        <p id="test-action-pending-help" className="sr-only">Wait for the display test action to finish.</p>
      </DialogContent>
    </Dialog>
  );
}
