import { Save, Settings2 } from "lucide-react";
import { useState } from "react";
import { toast } from "sonner";

import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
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
  Field,
  FieldDescription,
  FieldGroup,
  FieldLabel,
} from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Spinner } from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import {
  normalizeAppError,
  type AppSettings,
} from "@/lib/tauri";

type SettingsPageProps = {
  settings: AppSettings;
  onSave: (settings: AppSettings) => Promise<void>;
};

export function SettingsPage({ settings, onSave }: SettingsPageProps) {
  const [draft, setDraft] = useState(() => structuredClone(settings));
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const save = async () => {
    setSaving(true);
    setError(null);
    try {
      await onSave(draft);
      toast.success("Settings saved.");
    } catch (saveError) {
      setError(normalizeAppError(saveError).message);
    } finally {
      setSaving(false);
    }
  };

  return (
    <section className="standard-page" aria-labelledby="settings-heading">
      <header className="page-header">
        <div>
          <h1 id="settings-heading">Application settings</h1>
          <p>Startup, tray, and process-watcher behavior.</p>
        </div>
      </header>

      {error ? (
        <Alert variant="destructive">
          <Settings2 aria-hidden="true" />
          <AlertTitle>Settings could not be saved</AlertTitle>
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      ) : null}

      <Card className="settings-card">
        <CardHeader>
          <CardTitle>Application settings</CardTitle>
          <CardDescription>Changes are stored locally on this device.</CardDescription>
        </CardHeader>
        <CardContent>
          <FieldGroup>
            <Field orientation="horizontal">
              <div>
                <FieldLabel htmlFor="start-with-os">Start with OS</FieldLabel>
                <FieldDescription>Launch GameResX in the background after sign-in.</FieldDescription>
              </div>
              <Switch
                id="start-with-os"
                checked={draft.startWithOs}
                onCheckedChange={(checked) =>
                  setDraft((current) => ({ ...current, startWithOs: checked }))
                }
              />
            </Field>
            <Field orientation="horizontal">
              <div>
                <FieldLabel htmlFor="close-to-tray">Close to tray</FieldLabel>
                <FieldDescription>Keep automation running when this window closes.</FieldDescription>
              </div>
              <Switch
                id="close-to-tray"
                checked={draft.closeToTray}
                onCheckedChange={(checked) =>
                  setDraft((current) => ({ ...current, closeToTray: checked }))
                }
              />
            </Field>
            <Field orientation="horizontal">
              <div>
                <FieldLabel htmlFor="watcher-polling">Watcher polling</FieldLabel>
                <FieldDescription>Process scan interval in milliseconds (100–60000).</FieldDescription>
              </div>
              <Input
                id="watcher-polling"
                type="number"
                min={100}
                max={60_000}
                value={draft.watcherPollIntervalMs}
                onChange={(event) =>
                  setDraft((current) => ({
                    ...current,
                    watcherPollIntervalMs: Number(event.currentTarget.value),
                  }))
                }
              />
            </Field>
          </FieldGroup>
        </CardContent>
        <CardFooter>
          <Button onClick={() => void save()} disabled={saving}>
            {saving ? (
              <Spinner data-icon="inline-start" />
            ) : (
              <Save data-icon="inline-start" />
            )}
            Save settings
          </Button>
        </CardFooter>
      </Card>
    </section>
  );
}
