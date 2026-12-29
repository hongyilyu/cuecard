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
  /** The body in pieces. */
  parts: Part[];
  tags: string[];
  choices: Choice[];
  copy_count: number;
}

/** Words of a prompt, or the name of the choice whose value goes there. */
export type Part = { text: string } | { choice: string };

/** A part that a prompt leaves open. */
export interface Choice {
  name: string;
  options: string[];
  /** One of the options. Only a choice without options has none. */
  default: string | null;
}

/** The words you picked, by the name of the choice. */
export type Picks = Map<string, string>;

// Raycast doesn't get the PATH your terminal has. The app comes first because its
// window uses the command inside it too.
const PLACES = [
  "/Applications/Cuecard.app/Contents/MacOS/cuecard",
  `${homedir()}/Applications/Cuecard.app/Contents/MacOS/cuecard`,
  `${homedir()}/.cargo/bin/cuecard`,
];

const exec = promisify(execFile);

/** Prompts matching `query` that have `tag`, best first. Blank ones match everything. */
export async function list(query: string, tag: string): Promise<Prompt[]> {
  const prompts = await run<Prompt[]>(["list", "--query", query, "--tags", tag]);
  // An older Cuecard doesn't say where values go, so nothing can be picked.
  return prompts.map((prompt) =>
    prompt.parts ? prompt : { ...prompt, parts: [{ text: prompt.body }], choices: [] },
  );
}

/**
 * Puts the text of the prompt on the clipboard, with the picks or else the defaults in it,
 * and counts the copy. The text is the one given here, whatever is saved by now.
 */
export function copy({ id, body, choices }: Prompt, picks: Picks): Promise<Prompt> {
  const args = ["copy", String(id), "--stdin"];
  if (choices.length > 0) args.push("--choices", JSON.stringify(choices));
  for (const [name, words] of picks) args.push("--set", `${name}=${words}`);
  return run(args, body);
}

/** The choices that the text names. */
export function openChoices({ parts, choices }: Prompt): Choice[] {
  return choices.filter(({ name }) => parts.some((part) => "choice" in part && part.choice === name));
}

/** What a copy with these picks looks like. Shows the name of a choice without words. */
export function preview({ parts, choices }: Prompt, picks: Picks): string {
  const words = new Map(choices.map((choice) => [choice.name, picks.get(choice.name) ?? choice.default]));
  return parts.map((part) => ("text" in part ? part.text : words.get(part.choice) || part.choice)).join("");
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
