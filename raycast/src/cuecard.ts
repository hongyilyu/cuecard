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
  choices: Choice[];
  copy_count: number;
}

/** A part that a prompt leaves open. Its text says where, as `{{name}}`. */
export interface Choice {
  name: string;
  options: string[];
  /** One of the options. Only a choice without options has none. */
  default: string | null;
}

/** The words for each choice, by its name. */
export type Words = Map<string, string>;

// Raycast doesn't get the PATH your terminal has. The app comes first because its
// window uses the command inside it too.
const PLACES = [
  "/Applications/Cuecard.app/Contents/MacOS/cuecard",
  `${homedir()}/Applications/Cuecard.app/Contents/MacOS/cuecard`,
  `${homedir()}/.cargo/bin/cuecard`,
];

const exec = promisify(execFile);

// The same places as the command finds: from the last `{{` before a `}}`.
const PLACE = /\{\{(?!\{)((?:(?!\{\{|\}\})[^])*)\}\}/g;

/** Prompts matching `query` that have `tag`, best first. Blank ones match everything. */
export async function list(query: string, tag: string): Promise<Prompt[]> {
  const prompts = await run<Prompt[]>(["list", "--query", query, "--tags", tag]);
  // A Cuecard from before choices has none.
  return prompts.map((prompt) => ({ ...prompt, choices: prompt.choices ?? [] }));
}

/** Puts `text`, made from the prompt, on the clipboard and counts the copy. */
export function copy(id: number, text: string): Promise<Prompt> {
  return run(["copy", String(id), "--stdin"], text);
}

/** The choices that the text names. */
export function openChoices({ body, choices }: Prompt): Choice[] {
  const names = new Set([...body.matchAll(PLACE)].map(([, name]) => name.trim()));
  return choices.filter((choice) => names.has(choice.name));
}

/** The text with the words in it. Shows the name of a choice where they are empty. */
export function fill({ body, choices }: Prompt, words: Words = new Map()): string {
  return body.replace(PLACE, (place, name: string) => {
    const choice = choices.find((choice) => choice.name === name.trim());
    return choice ? (words.get(choice.name) ?? choice.default) || choice.name : place;
  });
}

async function run<T>(args: string[], input?: string): Promise<T> {
  const program = PLACES.find((place) => existsSync(place)) ?? "cuecard";
  try {
    const running = exec(program, args, { maxBuffer: Infinity });
    if (input !== undefined) {
      // A command that fails before it reads this says why itself.
      running.child.stdin?.on("error", () => {}).end(input);
    }
    const { stdout } = await running;
    return JSON.parse(stdout);
  } catch (error) {
    const { code, stderr } = error as { code?: unknown; stderr?: string };
    if (code === "ENOENT") {
      throw new Error(
        "Cuecard isn't installed. Move Cuecard.app to your Applications folder, or install the cuecard command.",
      );
    }
    // The command's own account of what went wrong, unless it crashed.
    throw stderr?.startsWith('{"error":') ? new Error(JSON.parse(stderr).error.message) : error;
  }
}
