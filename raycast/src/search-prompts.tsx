import { Action, ActionPanel, Icon, List, PopToRootType, showHUD, useNavigation } from "@raycast/api";
import { showFailureToast, usePromise } from "@raycast/utils";
import { useState } from "react";

import { copy, list, openChoices, preview, type Picks, type Prompt } from "./cuecard";
import { PickForm } from "./pick-form";

// The empty list says what went wrong.
const options = { onError: () => {} };

// Without picks, a prompt has its defaults.
const DEFAULTS: Picks = new Map();

export default function SearchPrompts() {
  const [query, setQuery] = useState("");
  const [tag, setTag] = useState("");
  const library = usePromise(list, ["", ""], options);
  const found = usePromise(list, [query, tag], options);
  const tags = tagsByCount(library.data ?? []);

  return (
    <List
      isLoading={found.isLoading}
      isShowingDetail
      onSearchTextChange={setQuery}
      searchBarPlaceholder="Search prompts"
      searchBarAccessory={
        tags.length > 0 ? (
          <List.Dropdown tooltip="Filter by Tag" onChange={setTag}>
            <List.Dropdown.Item title="All Tags" value="" />
            {tags.map((name) => (
              <List.Dropdown.Item key={name} title={name} value={name} />
            ))}
          </List.Dropdown>
        ) : null
      }
    >
      {found.error ? (
        <List.EmptyView icon={Icon.Warning} title="Can't Open Your Prompts" description={found.error.message} />
      ) : found.data?.length === 0 && !query && !tag ? (
        <List.EmptyView title="No Prompts Yet" description="Write your first one in the Cuecard app." />
      ) : (
        found.data?.map((prompt) => <Item key={prompt.id} prompt={prompt} />)
      )}
    </List>
  );
}

function Item({ prompt }: { prompt: Prompt }) {
  const { push } = useNavigation();
  const choices = openChoices(prompt);
  const pick = () => push(<PickForm prompt={prompt} choices={choices} onCopy={(picks) => copyAndClose(prompt, picks)} />);
  const needsWords = choices.some((choice) => choice.default === null);
  const copyAsIs = () => (needsWords ? pick() : copyAndClose(prompt, DEFAULTS));

  return (
    <List.Item
      title={prompt.label}
      detail={
        <List.Item.Detail
          markdown={plain(preview(prompt, DEFAULTS))}
          metadata={
            <List.Item.Detail.Metadata>
              {prompt.tags.length > 0 && (
                <List.Item.Detail.Metadata.TagList title="Tags">
                  {prompt.tags.map((tag) => (
                    <List.Item.Detail.Metadata.TagList.Item key={tag} text={tag} />
                  ))}
                </List.Item.Detail.Metadata.TagList>
              )}
              <List.Item.Detail.Metadata.Label title="Copies" text={String(prompt.copy_count)} />
            </List.Item.Detail.Metadata>
          }
        />
      }
      actions={
        <ActionPanel>
          {choices.length > 0 && <Action title="Choose Values" icon={Icon.BulletPoints} onAction={pick} />}
          <Action
            title={choices.length > 0 && !needsWords ? "Copy with Defaults" : "Copy"}
            icon={Icon.Clipboard}
            onAction={copyAsIs}
          />
        </ActionPanel>
      }
    />
  );
}

async function copyAndClose(prompt: Prompt, picks: Picks) {
  try {
    await copy(prompt, picks);
  } catch (error) {
    await showFailureToast(error, { title: "Couldn't copy the prompt" });
    return;
  }
  // Starts over the next time, with the new count.
  await showHUD("Copied to Clipboard", { popToRootType: PopToRootType.Immediate });
}

/** Every tag, most common first. */
function tagsByCount(prompts: Prompt[]): string[] {
  const counts = new Map<string, number>();
  for (const tag of prompts.flatMap((prompt) => prompt.tags)) {
    counts.set(tag, (counts.get(tag) ?? 0) + 1);
  }
  return [...counts].sort(([a, m], [b, n]) => n - m || (a < b ? -1 : 1)).map(([tag]) => tag);
}

/** Markdown that shows `text` as it is, inside a fence longer than any in the text. */
function plain(text: string): string {
  const longest = Math.max(2, ...(text.match(/`+/g) ?? []).map((ticks) => ticks.length));
  const fence = "`".repeat(longest + 1);
  return `${fence}\n${text}\n${fence}`;
}
