import { FolderOpen, Plus, X } from "lucide-react";
import { useId, useState } from "react";

import { AppErrorDetails } from "@/components/app-error-details";
import { Button } from "@/components/ui/button";
import { FieldDescription, FieldError } from "@/components/ui/field";
import { Input } from "@/components/ui/input";
import { programFileName, sameProgram } from "@/lib/programs";
import { normalizeAppError, type AppError, type Program } from "@/lib/tauri";

type ProgramsFieldProps = {
  label: string;
  programs: string[];
  onChange: (programs: string[]) => void;
  /** Opens the system's file picker. Only Windows has one, and only its programs end in .exe. */
  onBrowse?: () => Promise<Program | null>;
  hint?: string;
  problem?: string | null;
};

/** The programs whose start and exit mean the game is being played. */
export function ProgramsField({
  label, programs, onChange, onBrowse, hint, problem,
}: ProgramsFieldProps) {
  const id = useId();
  const [adding, setAdding] = useState(false);
  const [typed, setTyped] = useState("");
  const [browseError, setBrowseError] = useState<AppError | null>(null);
  const describedBy = [
    hint ? `${id}-hint` : null, problem ? `${id}-problem` : null,
  ].filter(Boolean).join(" ") || undefined;

  const add = (name: string) => {
    const program = programFileName(name, onBrowse !== undefined);
    setTyped("");
    if (program === "") return;
    setAdding(false);
    if (!programs.some((existing) => sameProgram(existing, program))) onChange([...programs, program]);
  };
  const browse = async () => {
    setBrowseError(null);
    try {
      const program = await onBrowse!();
      if (program) add(program.executableName);
    } catch (error) {
      setBrowseError(normalizeAppError(error));
    }
  };

  return (
    <div className="programs-field" role="group" aria-labelledby={`${id}-label`} aria-describedby={describedBy}>
      <span id={`${id}-label`} className="programs-label">{label}</span>
      <div className="programs-row">
        {programs.map((program) => (
          <span className="program-chip" key={program}>
            {program}
            <Button
              type="button" variant="ghost" size="icon-xs" aria-label={`Remove ${program}`}
              onClick={() => onChange(programs.filter((existing) => existing !== program))}
            ><X /></Button>
          </span>
        ))}
        {programs.length > 0 && !adding ? (
          <Button type="button" variant="outline" size="sm" className="program-add" onClick={() => setAdding(true)}>
            <Plus data-icon="inline-start" /> Add another program
          </Button>
        ) : (
          <>
            {onBrowse ? (
              <Button type="button" variant="outline" size="sm" onClick={() => void browse()}>
                <FolderOpen data-icon="inline-start" /> Browse for its .exe
              </Button>
            ) : null}
            <Input
              autoFocus={adding} aria-label="Program name" aria-invalid={Boolean(problem)} value={typed}
              placeholder={onBrowse ? "or type its name" : "Program name"}
              onChange={(event) => setTyped(event.currentTarget.value)}
              onBlur={() => add(typed)}
              onKeyDown={(event) => {
                if (event.key !== "Enter") return;
                event.preventDefault();
                add(typed);
              }}
            />
            <Button type="button" variant="outline" size="sm" onClick={() => add(typed)}>Add</Button>
          </>
        )}
      </div>
      {hint ? <FieldDescription id={`${id}-hint`}>{hint}</FieldDescription> : null}
      {problem ? <FieldError id={`${id}-problem`}>{problem}</FieldError> : null}
      {browseError ? <FieldError><AppErrorDetails error={browseError} /></FieldError> : null}
    </div>
  );
}
