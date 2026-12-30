import { useEffect, useId, useRef, useState } from "react";
import { Button, Input, Label, TextField } from "react-aria-components";
import type { Row } from "../../bindings/gosanja_web.js";
import { useDisplay } from "../i18n/display-text.ts";
import type { ShellCopy } from "../i18n/shell-copy.ts";
import { AtlasIcon } from "../icons/icons.tsx";
import { StatePanel } from "../ui/notice.tsx";
import { ShellDialog } from "../ui/shell-dialog.tsx";

export type Command = {
  id: string;
  title: string;
  detail?: string;
  shortcut?: string;
  action: () => void;
};
const badges: Readonly<Record<string, string>> = {
  function: "FN",
  method: "FN",
  struct: "STRUCT",
  class: "CLASS",
  module: "MOD",
  namespace: "MOD",
  interface: "TYPE",
  type: "TYPE",
  constant: "CONST",
  macro: "MACRO",
  enum: "ENUM",
  field: "FIELD",
};

// Options share the height of one list row, so a list of any length keeps its
// full scroll range while only the options around the visible part are in the
// document. Both numbers count options and exceed what the list shows at once.
const placedBefore = 20;
const placedFrom = 40;
const optionOffset = (item: number) => `calc(${item} * var(--list-row-min))`;

export function CommandDialog({
  copy,
  open,
  onClose,
  commands,
  search,
  openResult,
}: {
  copy: ShellCopy;
  open: boolean;
  onClose: () => void;
  commands: readonly Command[];
  search?: (query: string, signal?: AbortSignal) => Promise<Row[]>;
  openResult: (row: Row) => void;
}) {
  const listId = useId();
  const list = useRef<HTMLDivElement>(null);
  const { formatNumber, messages } = useDisplay();
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [matches, setMatches] = useState<{
    query: string;
    rows?: Row[];
    failed?: boolean;
  }>();
  const [visible, setVisible] = useState(0);
  const placeholder = search ? copy.commandPlaceholder : copy.commandsOnly;
  const value = query.trim();
  const commandOnly = value.startsWith(">");
  const isSearch = Boolean(value && !commandOnly && search);

  useEffect(() => {
    if (!open || !value || commandOnly || !search) return;
    const controller = new AbortController();
    const timer = setTimeout(() => {
      void search(value, controller.signal).then(
        (rows) => {
          if (!controller.signal.aborted) setMatches({ query: value, rows });
        },
        () => {
          if (!controller.signal.aborted)
            setMatches({ query: value, failed: true });
        },
      );
    }, 140);
    return () => {
      controller.abort();
      clearTimeout(timer);
    };
  }, [open, value, search, commandOnly]);

  const currentResult =
    isSearch && matches?.query === value ? matches : undefined;
  const found = currentResult?.rows ?? [];
  const commandQuery = (
    commandOnly ? value.slice(1).trim() : value
  ).toLowerCase();
  const visibleCommands =
    !value || commandOnly || !search
      ? commands.filter(({ title }) =>
          title.toLowerCase().includes(commandQuery),
        )
      : [];
  const total = found.length + visibleCommands.length;
  const active = Math.min(index, Math.max(0, total - 1));
  const optionId = (item: number) => `${listId}-option-${item}`;
  const activeId = total ? optionId(active) : undefined;
  const optionsIn = (pixels: number) =>
    list.current ? Math.floor((pixels / list.current.scrollHeight) * total) : 0;
  useEffect(() => {
    if (open && activeId)
      document.getElementById(activeId)?.scrollIntoView({ block: "nearest" });
    // A new list starts at its top without a scroll event.
    setVisible(optionsIn(list.current?.scrollTop ?? 0));
  }, [open, activeId, total, value]);
  const first = Math.max(0, Math.min(visible, total) - placedBefore);
  const last = Math.min(total, visible + placedFrom);
  const placed = Array.from(
    { length: Math.max(0, last - first) },
    (_, offset) => first + offset,
  );
  // The input names the active option by its ID, so it stays in the document
  // when the list is scrolled away from it.
  if (total && active < first) placed.unshift(active);
  if (total && active >= last) placed.push(active);
  const activate = (item: number) => {
    const result = found[item];
    const command = visibleCommands[item - found.length];
    if (!result && !command) return;
    onClose();
    if (result) openResult(result);
    else command.action();
  };

  return (
    <ShellDialog
      title={copy.command}
      variant="command"
      isOpen={open}
      onClose={onClose}
    >
      <TextField
        className="shell-command-input"
        value={query}
        onChange={(value) => {
          setQuery(value);
          setIndex(0);
        }}
      >
        <Label className="shell-visually-hidden">{placeholder}</Label>
        <Input
          autoFocus
          placeholder={placeholder}
          aria-controls={total ? listId : undefined}
          aria-activedescendant={activeId}
          autoComplete="off"
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing || !total) return;
            if (event.key === "ArrowDown" || event.key === "ArrowUp") {
              event.preventDefault();
              const offset = event.key === "ArrowDown" ? 1 : -1;
              setIndex((active + offset + total) % total);
            } else if (event.key === "PageDown" || event.key === "PageUp") {
              event.preventDefault();
              const page = Math.max(
                1,
                optionsIn(list.current?.clientHeight ?? 0) - 1,
              );
              const offset = event.key === "PageDown" ? page : -page;
              setIndex(Math.max(0, Math.min(total - 1, active + offset)));
            } else if (event.key === "Enter") {
              event.preventDefault();
              activate(active);
            }
          }}
        />
        {isSearch && currentResult?.rows && (
          <span className="shell-command-count" role="status">
            {copy.resultCount(formatNumber(currentResult.rows.length))}
          </span>
        )}
      </TextField>
      {total ? (
        <div className="shell-command-results">
          <div className="shell-settings-label">
            {found.length ? copy.commandResults : copy.commands}
          </div>
          <div
            role="listbox"
            id={listId}
            ref={list}
            aria-label={found.length ? copy.commandResults : copy.commands}
            onScroll={(event) =>
              setVisible(optionsIn(event.currentTarget.scrollTop))
            }
          >
            <div
              role="presentation"
              className="shell-command-options"
              style={{ height: optionOffset(total) }}
            >
              {placed.map((item) => {
                const row = found[item];
                const command = visibleCommands[item - found.length];
                return (
                  <div
                    role="option"
                    id={optionId(item)}
                    key={item}
                    className="shell-command-result"
                    aria-selected={active === item}
                    aria-posinset={item + 1}
                    aria-setsize={total}
                    data-active={active === item}
                    style={{ top: optionOffset(item) }}
                    onClick={() => activate(item)}
                  >
                    {row ? (
                      <SearchResult row={row} copy={copy} />
                    ) : (
                      command && (
                        <>
                          <AtlasIcon name="open" />
                          <span>{command.title}</span>
                          {command.detail && <small>{command.detail}</small>}
                          {command.shortcut && <kbd>{command.shortcut}</kbd>}
                        </>
                      )
                    )}
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      ) : value ? (
        <div className="shell-command-empty" role="status">
          <StatePanel
            heading="h3"
            reason={search ? undefined : copy.snapshotSearchHint}
            title={
              currentResult?.failed
                ? messages.requestFailed
                : isSearch && !currentResult
                  ? messages.startWorker
                  : isSearch
                    ? copy.noResult(value)
                    : copy.noCommand(value)
            }
          />
        </div>
      ) : null}
      <footer className="shell-command-footer">
        <span>
          <kbd>↑</kbd> <kbd>↓</kbd> {copy.keyboardMove}
        </span>
        <span>
          <kbd>Enter</kbd> {copy.keyboardOpen}
        </span>
        <span>
          <kbd>Esc</kbd> {copy.keyboardClose}
        </span>
        <Button
          className="shell-text-button shell-command-prefix"
          onPress={() => {
            setQuery(">");
            setIndex(0);
          }}
        >
          <kbd>{">"}</kbd> {copy.commands}
        </Button>
      </footer>
    </ShellDialog>
  );
}

function SearchResult({ row, copy }: { row: Row; copy: ShellCopy }) {
  const { text } = useDisplay();
  const path =
    row.location?.file ??
    (row.route?.kind === "file" ? row.route.path : undefined);
  const file = row.route?.kind === "file";
  const separator = path?.lastIndexOf("/") ?? -1;
  const name = file && path ? path.slice(separator + 1) : text(row.label);
  const where = file
    ? separator >= 0
      ? path?.slice(0, separator)
      : undefined
    : path;
  const rawKind = row.badge === undefined ? "" : text(row.badge);
  const badge = file
    ? "FILE"
    : (badges[rawKind.toLowerCase()] ?? (rawKind || copy.definitionKind));
  return (
    <>
      <span className="shell-result-kind" data-kind={badge}>
        {badge}
      </span>
      <span className="shell-result-name">{name}</span>
      {where && (
        <small>
          {where}
          {row.location && `:${row.location.line + 1}`}
        </small>
      )}
    </>
  );
}
