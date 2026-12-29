import { Action, ActionPanel, Form, Icon } from "@raycast/api";
import { useState } from "react";

import { fill, type Choice, type Prompt, type Words } from "./cuecard";

/** The last item of each menu. The others have a number. */
const OTHER = "other";

interface Props {
  prompt: Prompt;
  /** The ones to pick a value for. */
  choices: Choice[];
  onCopy: (words: Words) => Promise<void>;
}

/** Picks what goes into the open parts of a prompt, and shows the finished text below. */
export function PickForm({ prompt, choices, onCopy }: Props) {
  // By the name of the choice: the item picked in its menu, and what is in its field.
  const [picked, setPicked] = useState<Record<string, string>>({});
  const [typed, setTyped] = useState<Record<string, string>>({});
  const [asked, setAsked] = useState(false);

  const item = ({ name, options, default: start }: Choice) =>
    picked[name] ?? (start === null ? OTHER : String(options.indexOf(start)));
  const words: Words = Object.fromEntries(
    choices.map((choice) => [choice.name, choice.options[Number(item(choice))] ?? (typed[choice.name] ?? "").trim()]),
  );
  const missing = choices.filter((choice) => !words[choice.name]);

  return (
    <Form
      navigationTitle={prompt.label}
      actions={
        <ActionPanel>
          <Action.SubmitForm
            title="Copy"
            icon={Icon.Clipboard}
            onSubmit={() => (missing.length > 0 ? setAsked(true) : onCopy(words))}
          />
        </ActionPanel>
      }
    >
      {choices.map((choice, at) => (
        <Field
          key={choice.name}
          id={String(at)}
          choice={choice}
          item={item(choice)}
          onPick={(item) => setPicked((all) => ({ ...all, [choice.name]: item }))}
          typed={typed[choice.name] ?? ""}
          onType={(text) => setTyped((all) => ({ ...all, [choice.name]: text }))}
          error={asked && missing.includes(choice) ? "Type a value" : undefined}
        />
      ))}
      <Form.Separator />
      <Form.Description title="Prompt" text={fill(prompt, words)} />
    </Form>
  );
}

interface FieldProps {
  id: string;
  choice: Choice;
  item: string;
  onPick: (item: string) => void;
  typed: string;
  onType: (text: string) => void;
  error?: string;
}

/** A menu with the options, and a field for other words when that is picked. */
function Field({ id, choice, item, onPick, typed, onType, error }: FieldProps) {
  const hasMenu = choice.options.length > 0;
  return (
    <>
      {hasMenu && (
        <Form.Dropdown id={`menu-${id}`} title={choice.name} value={item} onChange={onPick}>
          {choice.options.map((option, at) => (
            <Form.Dropdown.Item key={option} title={option} value={String(at)} />
          ))}
          <Form.Dropdown.Item title="Other…" value={OTHER} />
        </Form.Dropdown>
      )}
      {item === OTHER && (
        <Form.TextField
          id={`field-${id}`}
          title={hasMenu ? "" : choice.name}
          placeholder={hasMenu ? "Something else" : "Type a value"}
          value={typed}
          onChange={onType}
          error={error}
        />
      )}
    </>
  );
}
