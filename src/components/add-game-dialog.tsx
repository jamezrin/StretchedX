import { AlertTriangle, FolderOpen, Info } from "lucide-react";
import { useEffect, useId, useState, type FormEvent } from "react";

import { AppErrorDetails } from "@/components/app-error-details";
import { ProgramsField } from "@/components/programs-field";
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import {
  Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle,
} from "@/components/ui/dialog";
import { Field, FieldError, FieldLabel } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { Spinner } from "@/components/ui/spinner";
import { Switch } from "@/components/ui/switch";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import { defaultDisplay } from "@/lib/displays";
import { newGameProblem, newGameShapes, type NewGame } from "@/lib/new-game";
import { sameProgram } from "@/lib/programs";
import type { ProfileShape } from "@/lib/shapes";
import {
  normalizeAppError, type AppError, type AppStatus, type Display, type FoundGames,
  type GameProfile, type StretchedXApi, type Program, type SteamGame,
} from "@/lib/tauri";

type AddGameDialogProps = {
  api: StretchedXApi;
  status: AppStatus;
  displays: Display[];
  profiles: GameProfile[];
  onAdd: (game: NewGame) => Promise<void>;
  onOpenProfile: (profileId: string) => void;
  onClose: () => void;
};

type Draft = NewGame & { startFolder: string | null };

const matches = (search: string, ...texts: string[]) =>
  texts.join(" ").toLowerCase().includes(search.trim().toLowerCase());

const addedProfile = (profiles: GameProfile[], steamAppId: number | null, program?: string) =>
  profiles.find(({ game }) =>
    (steamAppId !== null && game.steamAppId === steamAppId) ||
    (program !== undefined && game.executableMatchers.some(({ executableName }) =>
      sameProgram(executableName, program))));

const runningProgramsOf = (found: FoundGames, steamAppId: number) =>
  found.running
    .filter((program) => program.steamAppId === steamAppId)
    .map((program) => program.executableName);

export function AddGameDialog({
  api, status, displays, profiles, onAdd, onOpenProfile, onClose,
}: AddGameDialogProps) {
  const [found, setFound] = useState<FoundGames | null>(null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const shapes = newGameShapes(status, displays);

  // Coming back from a game, or from starting one, is when the list is most likely out of date.
  useEffect(() => {
    let latest = 0;
    const refresh = async () => {
      const request = ++latest;
      const next = await api.findGames().catch((error: unknown): FoundGames => ({
        running: [], steam: [], errors: [normalizeAppError(error)],
      }));
      if (request !== latest) return;
      setFound(next);
      setDraft((current) => current && current.steamAppId !== null && current.programs.length === 0
        ? { ...current, programs: runningProgramsOf(next, current.steamAppId) } : current);
    };
    const refreshOnReturn = () => void refresh();
    void refresh();
    window.addEventListener("focus", refreshOnReturn);
    return () => {
      latest = -1;
      window.removeEventListener("focus", refreshOnReturn);
    };
  }, [api]);

  const start = (game: Pick<Draft, "name" | "steamAppId" | "programs" | "startFolder">) => setDraft({
    ...game,
    shape: shapes.includes("4:3") ? "4:3" : "native",
    applyOnStart: true,
    restoreOnExit: true,
  });
  const chooseProgram = (program: Program) => {
    const added = addedProfile(profiles, program.steamAppId, program.executableName);
    if (added) onOpenProfile(added.id);
    else start({ ...program, programs: [program.executableName], startFolder: null });
  };
  const chooseSteamGame = (game: SteamGame) => {
    const added = addedProfile(profiles, game.appId);
    if (added) onOpenProfile(added.id);
    else start({
      name: game.name, steamAppId: game.appId, programs: [], startFolder: game.installDir,
    });
  };

  return (
    <Dialog open onOpenChange={(open) => { if (!open) onClose(); }}>
      <DialogContent className="add-game" aria-describedby={undefined}>
        {draft ? (
          <CheckGame
            draft={draft} status={status} displays={displays} shapes={["native", ...shapes]}
            running={found?.running ?? []}
            onChange={setDraft} onBack={() => setDraft(null)} onAdd={onAdd}
            onBrowse={() => api.chooseProgram(draft.startFolder)}
          />
        ) : (
          <PickGame
            found={found} profiles={profiles} watchesPrograms={status.capabilities.physicalSwitching}
            onChooseProgram={chooseProgram} onChooseSteamGame={chooseSteamGame}
            onBrowse={() => api.chooseProgram(null)}
          />
        )}
      </DialogContent>
    </Dialog>
  );
}

type PickGameProps = {
  found: FoundGames | null;
  profiles: GameProfile[];
  watchesPrograms: boolean;
  onChooseProgram: (program: Program) => void;
  onChooseSteamGame: (game: SteamGame) => void;
  onBrowse: () => Promise<Program | null>;
};

function PickGame({
  found, profiles, watchesPrograms, onChooseProgram, onChooseSteamGame, onBrowse,
}: PickGameProps) {
  const [search, setSearch] = useState("");
  const [browseError, setBrowseError] = useState<AppError | null>(null);
  const searchLabel = watchesPrograms
    ? "Search running programs and Steam games" : "Search Steam games";
  const running = (found?.running ?? []).filter((program) =>
    matches(search, program.name, program.executableName));
  const steam = (found?.steam ?? []).filter((game) =>
    matches(search, game.name) && !found!.running.some((program) => program.steamAppId === game.appId));

  const browse = async () => {
    setBrowseError(null);
    try {
      const program = await onBrowse();
      if (program) onChooseProgram(program);
    } catch (error) {
      setBrowseError(normalizeAppError(error));
    }
  };

  return (
    <>
      <DialogHeader>
        <DialogTitle>Add game</DialogTitle>
        <Input
          type="search" aria-label={searchLabel} placeholder={searchLabel}
          value={search} onChange={(event) => setSearch(event.currentTarget.value)}
        />
      </DialogHeader>
      <div className="add-game-list">
        {[...(found?.errors ?? []), ...(browseError ? [browseError] : [])].map((error) => (
          <Alert variant="destructive" key={error.code}>
            <AlertTriangle aria-hidden="true" />
            <AlertTitle>Something went wrong</AlertTitle>
            <AlertDescription><AppErrorDetails error={error} /></AlertDescription>
          </Alert>
        ))}
        {found === null ? (
          <p className="add-game-message" role="status"><Spinner /> Looking for games…</p>
        ) : running.length + steam.length === 0 ? (
          <p className="add-game-message">
            {watchesPrograms
              ? "Nothing matches. Start the game, or browse for its .exe file."
              : "Nothing matches. Check that the game is installed with Steam."}
          </p>
        ) : null}
        {running.length > 0 ? (
          <GameList title="Running now">
            {running.map((program, index) => (
              <GameRow
                key={`${program.executableName}-${index}`}
                name={program.name} detail={program.executableName} icon={program.icon}
                state={addedProfile(profiles, program.steamAppId, program.executableName) ? "Added" : "Running"}
                onClick={() => onChooseProgram(program)}
              />
            ))}
          </GameList>
        ) : null}
        {steam.length > 0 ? (
          <GameList title="Steam">
            {steam.map((game) => (
              <GameRow
                key={game.appId} name={game.name} detail="Installed with Steam" icon={null}
                state={addedProfile(profiles, game.appId) ? "Added" : null}
                onClick={() => onChooseSteamGame(game)}
              />
            ))}
          </GameList>
        ) : null}
      </div>
      {watchesPrograms ? (
        <DialogFooter>
          <span>Game not listed?</span>
          <Button variant="outline" onClick={() => void browse()}>
            <FolderOpen data-icon="inline-start" /> Browse for its .exe
          </Button>
        </DialogFooter>
      ) : null}
    </>
  );
}

function GameList({ title, children }: { title: string; children: React.ReactNode }) {
  const id = useId();
  return (
    <section>
      <h3 id={id}>{title}</h3>
      <ul aria-labelledby={id}>{children}</ul>
    </section>
  );
}

type GameRowProps = {
  name: string;
  detail: string;
  icon: string | null;
  state: "Added" | "Running" | null;
  onClick: () => void;
};

function GameRow({ name, detail, icon, state, onClick }: GameRowProps) {
  return (
    <li>
      <button type="button" className="add-game-row" onClick={onClick}>
        {icon ? <img src={icon} alt="" /> : <span className="add-game-letter" aria-hidden="true">{name.slice(0, 1)}</span>}
        <span className="add-game-name">{name}<small>{detail}</small></span>
        {state ? <span className="add-game-state" data-state={state}>{state}</span> : null}
      </button>
    </li>
  );
}

type CheckGameProps = {
  draft: Draft;
  status: AppStatus;
  displays: Display[];
  shapes: ProfileShape[];
  running: Program[];
  onChange: (draft: Draft) => void;
  onBack: () => void;
  onAdd: (game: NewGame) => Promise<void>;
  onBrowse: () => Promise<Program | null>;
};

function CheckGame({
  draft, status, displays, shapes, running, onChange, onBack, onAdd, onBrowse,
}: CheckGameProps) {
  const id = useId();
  const [pending, setPending] = useState(false);
  const [saveError, setSaveError] = useState<AppError | null>(null);
  const watchesPrograms = status.capabilities.physicalSwitching;
  const problem = saveError ?? newGameProblem(status, displays);
  const hasName = draft.name.trim() !== "";
  const needsProgram = watchesPrograms && draft.programs.length === 0;
  const blocked = !hasName || needsProgram || newGameProblem(status, displays) !== null;
  const changesNow = watchesPrograms && !status.automationPaused && draft.applyOnStart &&
    running.some((program) =>
      draft.programs.some((name) => sameProgram(name, program.executableName)));
  const display = defaultDisplay(displays);

  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (blocked || pending) return;
    setPending(true);
    setSaveError(null);
    try {
      await onAdd(draft);
    } catch (error) {
      setSaveError(normalizeAppError(error));
      setPending(false);
    }
  };

  return (
    <form className="add-game-check" onSubmit={(event) => void submit(event)}>
      <DialogHeader><DialogTitle>Check and add</DialogTitle></DialogHeader>
      <div className="add-game-fields">
        {problem ? (
          <Alert variant="destructive">
            <AlertTriangle aria-hidden="true" />
            <AlertTitle>The game cannot be added</AlertTitle>
            <AlertDescription><AppErrorDetails error={problem} /></AlertDescription>
          </Alert>
        ) : null}
        <Field data-invalid={!hasName}>
          <FieldLabel htmlFor={`${id}-name`}>Name</FieldLabel>
          <Input
            id={`${id}-name`} autoFocus value={draft.name} aria-invalid={!hasName}
            aria-describedby={hasName ? undefined : `${id}-name-problem`}
            onChange={(event) => onChange({ ...draft, name: event.currentTarget.value })}
          />
          {hasName ? null : <FieldError id={`${id}-name-problem`}>Enter a name for this game.</FieldError>}
        </Field>
        {watchesPrograms ? (
          <ProgramsField
            label="Switch when this program starts" programs={draft.programs}
            onChange={(programs) => onChange({ ...draft, programs })} onBrowse={onBrowse}
            hint={!needsProgram ? undefined : draft.steamAppId === null
              ? "Choose the program that starts when you play this game."
              : "Choose its .exe, or start the game and come back here."}
          />
        ) : null}
        <Field>
          <FieldLabel id={`${id}-shape`}>{display ? `Shape on ${display.name}` : "Shape"}</FieldLabel>
          <ToggleGroup
            type="single" variant="outline" spacing={0} aria-labelledby={`${id}-shape`}
            value={draft.shape}
            onValueChange={(shape) => {
              if (shape) onChange({ ...draft, shape: shape as ProfileShape });
            }}
          >
            {shapes.map((shape) => (
              <ToggleGroupItem key={shape} value={shape}>{shape === "native" ? "Native" : shape}</ToggleGroupItem>
            ))}
          </ToggleGroup>
        </Field>
        {watchesPrograms ? (
          <div className="add-game-switches">
            <Field orientation="horizontal">
              <Switch
                id={`${id}-start`} checked={draft.applyOnStart}
                onCheckedChange={(applyOnStart) => onChange({ ...draft, applyOnStart })}
              />
              <FieldLabel htmlFor={`${id}-start`}>Switch when the game starts</FieldLabel>
            </Field>
            <Field orientation="horizontal">
              <Switch
                id={`${id}-exit`} checked={draft.restoreOnExit}
                onCheckedChange={(restoreOnExit) => onChange({ ...draft, restoreOnExit })}
              />
              <FieldLabel htmlFor={`${id}-exit`}>Put my desktop back when it closes</FieldLabel>
            </Field>
          </div>
        ) : null}
        {changesNow ? (
          <p className="add-game-note" role="status">
            <Info aria-hidden="true" />
            {`${draft.name.trim() || "This game"} is running, so your screen changes as soon as you add it.`}
          </p>
        ) : null}
      </div>
      <DialogFooter>
        <Button type="button" variant="outline" disabled={pending} onClick={onBack}>Back</Button>
        <Button type="submit" disabled={blocked || pending}>
          {pending ? <Spinner data-icon="inline-start" /> : null} Add game
        </Button>
      </DialogFooter>
    </form>
  );
}
