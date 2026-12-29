import { Action, ActionPanel, Form, Icon } from "@raycast/api";
import { useRef, useState, type Ref } from "react";

import { fill, type Choice, type Prompt, type Words } from "./cuecard";

/** The last item of each menu. The others have a number. */
const OTHER = "other";

interface Props {
  prompt: Prompt;
  /** The ones to pick a value for. */
  choices: Choice[];
  onCopy: (text: string) => Promise<void>;
}

/** Picks what goes into the open parts of a prompt, and shows the finished text below. */
export function PickForm({ prompt, choices, onCopy }: Props) {
  // By the name of the choice: the item picked in its menu, and what is in its field.
  const [picked, setPicked] = useState(new Map<string, string>());
  const [typed, setTyped] = useState(new Map<string, string>());
  const [asked, setAsked] = useState(false);
  const firstMissing = useRef<Form.TextField>(null);

  const item = ({ name, options, default: start }: Choice) =>
    picked.get(name) ?? (start === null ? OTHER : String(options.indexOf(start)));
  const words: Words = new Map(
    choices.map((choice) => [choice.name, choice.options[Number(item(choice))] ?? typed.get(choice.name)?.trim() ?? ""]),
  );
  const missing = choices.filter((choice) => !words.get(choice.name));
  const text = fill(prompt, words);

  function submit() {
    if (missing.length === 0) return onCopy(text);
    setAsked(true);
    firstMissing.current?.focus();
  }

  return (
    <Form
      navigationTitle={prompt.label}
      actions={
        <ActionPanel>
          <Action.SubmitForm title="Copy" icon={Icon.Clipboard} onSubmit={submit} />
        </ActionPanel>
      }
    >
      {choices.map((choice, at) => (
        <Field
          key={choice.name}
          id={String(at)}
          choice={choice}
          item={item(choice)}
          onPick={(item) => setPicked((all) => new Map(all).set(choice.name, item))}
          typed={typed.get(choice.name) ?? ""}
          onType={(text) => setTyped((all) => new Map(all).set(choice.name, text))}
          error={asked && missing.includes(choice) ? "Type a value" : undefined}
          autoFocus={choice === choices.find(({ options }) => options.length === 0)}
          fieldRef={choice === missing[0] ? firstMissing : undefined}
        />
      ))}
      <Form.Separator />
      <Form.Description title="Prompt" text={text} />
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
  autoFocus: boolean;
  fieldRef?: Ref<Form.TextField>;
}

/** A menu with the options, and a field for other words when that is picked. */
function Field({ id, choice, item, onPick, typed, onType, error, autoFocus, fieldRef }: FieldProps) {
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
          ref={fieldRef}
          title={hasMenu ? "Other" : choice.name}
          placeholder={hasMenu ? "Something else" : "Type a value"}
          value={typed}
          onChange={onType}
          error={error}
          autoFocus={autoFocus}
        />
      )}
    </>
  );
}
