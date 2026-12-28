// Runs the `cuecard` command, which owns the library and the clipboard.

import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { promisify } from "node:util";

export interface Prompt {
  id: number;
  /** What to call the prompt in the list: its title, or else its first non-blank line. */
  label: string;
  body: string;
  tags: string[];
  copy_count: number;
}

// Raycast doesn't get the PATH your terminal has. The app comes first because its
// window uses the command inside it too.
const PLACES = ["/Applications/Cuecard.app/Contents/MacOS/cuecard", `${homedir()}/.cargo/bin/cuecard`];

/** Prompts matching `query` that have `tag`, best first. Blank ones match everything. */
export function list(query: string, tag: string): Promise<Prompt[]> {
  return run("list", "--query", query, "--tags", tag);
}

/** Puts the prompt on the clipboard and counts the copy. */
export function copy(id: number): Promise<Prompt> {
  return run("copy", String(id));
}

async function run<T>(...args: string[]): Promise<T> {
  const program = PLACES.find((place) => existsSync(place));
  if (!program) {
    throw new Error("Cuecard isn't installed. Move Cuecard.app to your Applications folder.");
  }
  try {
    const { stdout } = await promisify(execFile)(program, args, { maxBuffer: Infinity });
    return JSON.parse(stdout);
  } catch (error) {
    // The command's own account of what went wrong.
    const { stderr } = error as { stderr?: string };
    throw stderr ? new Error(JSON.parse(stderr).error.message) : error;
  }
}
