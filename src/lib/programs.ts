/** Windows ignores case in file names, and two games never differ only by it. */
export const sameProgram = (left: string, right: string) =>
  left.toLowerCase() === right.toLowerCase();

/** Turns what a user typed or pasted into the file name Stretched X watches for. */
export function programFileName(typed: string, isWindows: boolean): string {
  const name = typed.replaceAll('"', "").split(/[\\/]/).at(-1)!.trim();
  return isWindows && name !== "" && !/\.exe$/i.test(name) ? `${name}.exe` : name;
}
