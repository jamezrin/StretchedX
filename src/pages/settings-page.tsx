import { Save, Settings2 } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { AppErrorDetails } from "@/components/app-error-details";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from "@/components/ui/card";
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Spinner } from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { normalizeAppError, type AppError, type AppSettings } from "@/lib/tauri";

type SettingsPageProps = {
  /** False when the backend only prepares launch options, so these settings do nothing. */
  runsInBackground: boolean;
  settings: AppSettings;
  draft: AppSettings;
  onDraftChange: (settings: AppSettings) => void;
  onSave: (settings: AppSettings) => Promise<void>;
};

export function SettingsPage({ runsInBackground, settings, draft, onDraftChange, onSave }: SettingsPageProps) {
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const dirty = JSON.stringify(settings) !== JSON.stringify(draft);
  const pollingInvalid = draft.watcherPollIntervalMs < 100 || draft.watcherPollIntervalMs > 60_000;
  const saveHelp = pollingInvalid ? "watcher-polling-error" : saving
    ? "settings-saving-help" : !dirty ? "settings-pristine-help" : undefined;
  const save = async () => {
    if (pollingInvalid) return;
    setSaving(true);
    setError(null);
    try {
      await onSave(draft);
      toast.success("Settings saved.");
    } catch (saveError) {
      setError(normalizeAppError(saveError));
    } finally {
      setSaving(false);
    }
  };

  if (!runsInBackground) {
    return (
      <section className="standard-page" aria-labelledby="settings-heading">
        <header className="page-header"><div><h1 id="settings-heading">Application settings</h1><p>There is nothing to set up here.</p></div></header>
        <p>Stretched X only prepares launch options on this computer, so it does no background work. Closing the window quits the app.</p>
      </section>
    );
  }

  return (
    <section className="standard-page" aria-labelledby="settings-heading">
      <header className="page-header"><div><h1 id="settings-heading">Application settings</h1><p>Startup, tray, and process-watcher behavior.</p></div></header>
      {error ? <Alert variant="destructive"><Settings2 aria-hidden="true" /><AlertTitle>Settings could not be saved</AlertTitle><AlertDescription><AppErrorDetails error={error} /></AlertDescription></Alert> : null}
      <Card className="settings-card">
        <CardHeader><CardTitle>Application settings</CardTitle><CardDescription>Changes are stored locally on this device.</CardDescription></CardHeader>
        <CardContent><FieldGroup>
          <Field orientation="horizontal"><div><FieldLabel htmlFor="start-with-os">Start with OS</FieldLabel><FieldDescription>Launch Stretched X in the background after sign-in.</FieldDescription></div><Switch id="start-with-os" checked={draft.startWithOs} onCheckedChange={(checked) => onDraftChange({ ...draft, startWithOs: checked })} /></Field>
          <Field orientation="horizontal"><div><FieldLabel htmlFor="close-to-tray">Close to tray</FieldLabel><FieldDescription>Keep automation running when this window closes.</FieldDescription></div><Switch id="close-to-tray" checked={draft.closeToTray} onCheckedChange={(checked) => onDraftChange({ ...draft, closeToTray: checked })} /></Field>
          <Field orientation="horizontal" data-invalid={pollingInvalid}>
            <div><FieldLabel htmlFor="watcher-polling">Watcher polling</FieldLabel><FieldDescription>Process scan interval in milliseconds (100–60000).</FieldDescription>{pollingInvalid ? <FieldError id="watcher-polling-error">Enter a value from 100 through 60000.</FieldError> : null}</div>
            <Input
              id="watcher-polling" type="number" min={100} max={60_000}
              value={draft.watcherPollIntervalMs} aria-invalid={pollingInvalid}
              aria-describedby={pollingInvalid ? "watcher-polling-error" : undefined}
              onChange={(event) => onDraftChange({ ...draft, watcherPollIntervalMs: Number(event.currentTarget.value) })}
            />
          </Field>
        </FieldGroup></CardContent>
        <CardFooter><Button onClick={() => void save()} disabled={saving || !dirty || pollingInvalid} aria-describedby={saveHelp}>{saving ? <Spinner data-icon="inline-start" /> : <Save data-icon="inline-start" />} Save settings</Button></CardFooter>
      </Card>
      <p id="settings-saving-help" className="sr-only">Wait while settings are being saved.</p>
      <p id="settings-pristine-help" className="sr-only">Settings have no unsaved changes.</p>
    </section>
  );
}
