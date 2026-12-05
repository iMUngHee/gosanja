import { useEffect, useId, useRef, useState } from "react";
import {
  Button,
  Input,
  Label,
  ListBox,
  ListBoxItem,
  TextField,
} from "react-aria-components";
import type { Row } from "../../bindings/gosanja_web.js";
import type { SearchMatches } from "../data/find.ts";
import { useDisplay } from "../i18n/display-text.ts";
import type { ShellCopy } from "../i18n/shell-copy.ts";
import { AtlasIcon } from "../icons/icons.tsx";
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
  search?: (query: string, signal?: AbortSignal) => Promise<SearchMatches>;
  openResult: (row: Row) => void;
}) {
  const listId = useId();
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const { text, formatNumber, messages } = useDisplay();
  const [query, setQuery] = useState("");
  const [index, setIndex] = useState(0);
  const [matches, setMatches] = useState<{
    query: string;
    result?: SearchMatches;
    failed?: boolean;
  }>();
  const value = query.trim();
  const commandOnly = value.startsWith(">");
  const isSearch = Boolean(value && !commandOnly && search);

  useEffect(() => {
    if (!open || !value || commandOnly || !search) return;
    const controller = new AbortController();
    const timer = setTimeout(() => {
      void search(value, controller.signal).then(
        (result) => {
          if (!controller.signal.aborted) setMatches({ query: value, result });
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

  const currentResult = matches?.query === value ? matches : undefined;
  const found = currentResult?.result?.rows ?? [];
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
  useEffect(() => {
    const option = list.current?.querySelector<HTMLElement>(
      '[data-active="true"]',
    );
    if (option) {
      input.current?.setAttribute("aria-activedescendant", option.id);
      option.scrollIntoView({ block: "nearest" });
    } else input.current?.removeAttribute("aria-activedescendant");
  }, [active, total, value]);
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
        <Label className="shell-visually-hidden">
          {copy.commandPlaceholder}
        </Label>
        <Input
          ref={input}
          autoFocus
          placeholder={copy.commandPlaceholder}
          aria-controls={listId}
          autoComplete="off"
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing || !total) return;
            if (event.key === "ArrowDown" || event.key === "ArrowUp") {
              event.preventDefault();
              const offset = event.key === "ArrowDown" ? 1 : -1;
              setIndex((active + offset + total) % total);
            } else if (event.key === "Enter") {
              event.preventDefault();
              activate(active);
            }
          }}
        />
        {isSearch && currentResult?.result && (
          <span className="shell-command-count" role="status">
            {copy.resultCount(formatNumber(currentResult.result.total))}
          </span>
        )}
      </TextField>
      {total ? (
        <div className="shell-command-results">
          <div className="shell-settings-label">
            {found.length ? copy.commandResults : copy.commands}
          </div>
          <ListBox
            id={listId}
            ref={list}
            aria-label={found.length ? copy.commandResults : copy.commands}
          >
            {found.map((row, item) => {
              const path =
                row.location?.file ??
                (row.route?.kind === "file" ? row.route.path : undefined);
              const file = row.route?.kind === "file";
              const separator = path?.lastIndexOf("/") ?? -1;
              const name =
                file && path ? path.slice(separator + 1) : text(row.label);
              const where = file
                ? separator >= 0
                  ? path?.slice(0, separator)
                  : undefined
                : path;
              const rawKind = row.badge === undefined ? "" : text(row.badge);
              const badge = file
                ? "FILE"
                : (badges[rawKind.toLowerCase()] ??
                  (rawKind || copy.definitionKind));
              return (
                <ListBoxItem
                  id={`result-${item}`}
                  key={`result-${item}`}
                  textValue={name}
                  className="shell-command-result"
                  data-active={active === item}
                  onAction={() => activate(item)}
                >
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
                </ListBoxItem>
              );
            })}
            {visibleCommands.map((item, offset) => (
              <ListBoxItem
                id={item.id}
                key={item.id}
                textValue={item.title}
                className="shell-command-result"
                data-active={active === found.length + offset}
                onAction={() => activate(found.length + offset)}
              >
                <AtlasIcon name="open" />
                <span>{item.title}</span>
                {item.detail && <small>{item.detail}</small>}
                {item.shortcut && <kbd>{item.shortcut}</kbd>}
              </ListBoxItem>
            ))}
          </ListBox>
        </div>
      ) : value ? (
        <p className="shell-command-empty" role="status">
          {currentResult?.failed
            ? messages.requestFailed
            : isSearch && !currentResult
              ? messages.startWorker
              : copy.noResult(value)}
        </p>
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
