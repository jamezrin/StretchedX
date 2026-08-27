import { Check, RotateCcw, TimerReset } from "lucide-react";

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
  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : void onRevert())}>
      <DialogContent showCloseButton={false}>
        <DialogHeader>
          <div className="dialog-icon" aria-hidden="true">
            <TimerReset />
          </div>
          <DialogTitle>Testing display profile</DialogTitle>
          <DialogDescription>
            Reverting automatically in <strong>{secondsRemaining} seconds</strong>.
            Keep the display only if everything is readable.
          </DialogDescription>
        </DialogHeader>
        <Progress value={(secondsRemaining / 15) * 100} aria-label="Test time remaining" />
        <DialogFooter>
          <Button variant="outline" onClick={() => void onRevert()} autoFocus>
            <RotateCcw data-icon="inline-start" />
            Revert now
          </Button>
          <Button onClick={() => void onKeep()}>
            <Check data-icon="inline-start" />
            Keep changes
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
