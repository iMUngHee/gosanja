import { useState } from "react";
import {
  Button,
  ColorField,
  FileTrigger,
  Heading,
  Input,
  Label,
  ToggleButton,
  ToggleButtonGroup,
} from "react-aria-components";
import type { MapDirection } from "../data/navigation.ts";
import type { Locale } from "../i18n/locale.ts";
import type { ShellCopy } from "../i18n/shell-copy.ts";
import {
  colourAt,
  contrast,
  isColour,
  readPalette,
  tokenNames,
  writePalette,
  type Colour,
  type Palette,
  type Token,
} from "../theme/palette.ts";
import { themes } from "../theme/schemes.ts";
import { ShellDialog } from "../ui/shell-dialog.tsx";
import { AtlasIcon } from "../icons/icons.tsx";

const paletteNames = [...themes, "Custom"] as const;
const colourFields = [
  "bg",
  "fg",
  "accent",
  "kind.dir",
  "kind.file",
  "code.keyword",
] as const;

export function Settings({
  copy,
  open,
  onClose,
  palette,
  setPalette,
  language,
  setLanguage,
  direction,
  setDirection,
  counts,
  setCounts,
  alwaysMapLabels,
  setAlwaysMapLabels,
  restore,
}: {
  copy: ShellCopy;
  open: boolean;
  onClose: () => void;
  palette: Palette;
  setPalette: (palette: Palette) => void;
  language?: Locale;
  setLanguage: (language?: Locale) => void;
  direction: MapDirection;
  setDirection: (direction: MapDirection) => void;
  counts: boolean;
  setCounts: (counts: boolean) => void;
  alwaysMapLabels: boolean;
  setAlwaysMapLabels: (show: boolean) => void;
  restore: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const [feedback, setFeedback] = useState("");
  const captions: Partial<Record<Token, string>> = {
    bg: copy.background,
    fg: copy.foreground,
    accent: copy.accent,
    "kind.dir": copy.directory,
    "kind.file": copy.fileCard,
    "code.keyword": copy.keyword,
  };
  const edit = (token: Token, value: Colour) => {
    const custom =
      palette.name === "Custom"
        ? palette.custom
        : { base: palette.name, colors: {} };
    setPalette({
      name: "Custom",
      custom: { ...custom, colors: { ...custom.colors, [token]: value } },
    });
  };
  const reset = (token: Token) => {
    const colors = { ...palette.custom.colors };
    delete colors[token];
    setPalette({ name: "Custom", custom: { ...palette.custom, colors } });
  };
  const importColours = async (file: File) => {
    try {
      const imported =
        file.size <= 8192 ? readPalette(await file.text()) : undefined;
      if (!imported) {
        setFeedback(copy.invalidPalette);
        return;
      }
      setPalette({
        name: "Custom",
        custom: imported.unknown.length
          ? {
              ...imported.palette,
              colors: { ...palette.custom.colors, ...imported.palette.colors },
            }
          : imported.palette,
      });
      setFeedback(
        imported.unknown.length
          ? copy.unknownColours(imported.unknown.join(", "))
          : "",
      );
    } catch {
      setFeedback(copy.invalidPalette);
    }
  };
  const exportColours = () => {
    const custom =
      palette.name === "Custom"
        ? palette.custom
        : { base: palette.name, colors: {} };
    const url = URL.createObjectURL(
      new Blob([writePalette(custom)], { type: "application/json" }),
    );
    const link = document.createElement("a");
    link.href = url;
    link.download = "gosanja-colors.json";
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 0);
  };
  return (
    <ShellDialog
      title={copy.settings}
      variant="settings"
      isOpen={open}
      onClose={onClose}
    >
      <header className="shell-modal-header">
        <Heading slot="title">{copy.settings}</Heading>
        <Button
          className="shell-icon-button"
          onPress={onClose}
          aria-label={copy.close}
        >
          <AtlasIcon name="close" />
        </Button>
      </header>
      <div className="shell-settings-content">
        <div className="shell-settings-label">{copy.scheme}</div>
        <ToggleButtonGroup
          aria-label={copy.scheme}
          selectionMode="single"
          disallowEmptySelection
          selectedKeys={[palette.name]}
          className="shell-swatches"
          onSelectionChange={(keys) => {
            const name = paletteNames.find((theme) => keys.has(theme));
            if (name) setPalette({ ...palette, name });
          }}
        >
          {paletteNames.map((name) => (
            <ToggleButton id={name} key={name}>
              <span className="shell-swatches-strip" aria-hidden="true">
                {(["bar", "accent", "code.keyword", "success"] as const).map(
                  (token) => (
                    <span
                      key={token}
                      style={{
                        backgroundColor: colourAt({ ...palette, name }, token),
                      }}
                    />
                  ),
                )}
              </span>
              {name === "Custom" ? copy.custom : name}
            </ToggleButton>
          ))}
        </ToggleButtonGroup>
        <div className="shell-colour-rows">
          {(expanded ? tokenNames : colourFields).map((token) => {
            const value = colourAt(palette, token);
            const caption = captions[token] ?? token;
            const against =
              token === "fg" || token === "tertiary"
                ? "bg"
                : token === "secondary"
                  ? "pressed"
                  : token === "bg"
                    ? "fg"
                    : undefined;
            const ratio =
              against && contrast(value, colourAt(palette, against));
            return (
              <div className="shell-colour-row" key={token}>
                <span aria-hidden="true" style={{ backgroundColor: value }} />
                <ColorField
                  value={value}
                  onChange={(colour) => {
                    const value = colour?.toString("hex").toLowerCase();
                    if (isColour(value)) edit(token, value);
                  }}
                >
                  <Label>{caption}</Label>
                  <code aria-hidden="true">{token}</code>
                  <span className="shell-colour-reset">
                    {palette.name === "Custom" &&
                      palette.custom.colors[token] && (
                        <Button
                          className="shell-icon-button"
                          onPress={() => reset(token)}
                          aria-label={`${copy.resetColour} ${caption}`}
                        >
                          ↶
                        </Button>
                      )}
                  </span>
                  <Input spellCheck={false} />
                </ColorField>
                {palette.name === "Custom" &&
                  typeof ratio === "number" &&
                  ratio < 4.5 && (
                    <span role="status" className="shell-contrast-note">
                      {copy.lowContrast(ratio.toFixed(2))}
                    </span>
                  )}
              </div>
            );
          })}
          <Button
            className="shell-text-button"
            onPress={() => setExpanded(!expanded)}
          >
            {expanded ? copy.lessColours : copy.moreColours}
          </Button>
        </div>
        <div className="shell-settings-row">
          <span>{copy.customHint}</span>
          <div>
            <FileTrigger
              acceptedFileTypes={[".json"]}
              onSelect={(files) => {
                const file = files?.[0];
                if (file) void importColours(file);
              }}
            >
              <Button className="shell-button">{copy.import}</Button>
            </FileTrigger>
            <Button className="shell-button" onPress={exportColours}>
              {copy.export}
            </Button>
          </div>
        </div>
        {feedback && <p role="status">{feedback}</p>}
        <div className="shell-settings-row">
          <span>{copy.language}</span>
          <ToggleButtonGroup
            aria-label={copy.language}
            className="shell-segment"
            selectionMode="single"
            disallowEmptySelection
            selectedKeys={[language ?? "auto"]}
            onSelectionChange={(keys) =>
              setLanguage(
                keys.has("en") ? "en" : keys.has("ko") ? "ko" : undefined,
              )
            }
          >
            <ToggleButton id="auto">{copy.followBrowser}</ToggleButton>
            <ToggleButton id="ko" aria-label="한국어">
              한국어
            </ToggleButton>
            <ToggleButton id="en" aria-label="English">
              English
            </ToggleButton>
          </ToggleButtonGroup>
        </div>
        <div className="shell-settings-row">
          <span>{copy.mapDirection}</span>
          <ToggleButtonGroup
            aria-label={copy.mapDirection}
            className="shell-segment"
            selectionMode="single"
            disallowEmptySelection
            selectedKeys={[direction]}
            onSelectionChange={(keys) =>
              setDirection(keys.has("right") ? "right" : "down")
            }
          >
            <ToggleButton id="down">{copy.down}</ToggleButton>
            <ToggleButton id="right">{copy.right}</ToggleButton>
          </ToggleButtonGroup>
        </div>
        <div className="shell-settings-row">
          <span>{copy.showCounts}</span>
          <ToggleButtonGroup
            aria-label={copy.showCounts}
            className="shell-segment"
            selectionMode="single"
            disallowEmptySelection
            selectedKeys={[counts ? "on" : "off"]}
            onSelectionChange={(keys) => setCounts(keys.has("on"))}
          >
            <ToggleButton id="on">{copy.on}</ToggleButton>
            <ToggleButton id="off">{copy.off}</ToggleButton>
          </ToggleButtonGroup>
        </div>
        <div className="shell-settings-row">
          <span>{copy.alwaysMapLabels}</span>
          <ToggleButtonGroup
            aria-label={copy.alwaysMapLabels}
            className="shell-segment"
            selectionMode="single"
            disallowEmptySelection
            selectedKeys={[alwaysMapLabels ? "on" : "off"]}
            onSelectionChange={(keys) => setAlwaysMapLabels(keys.has("on"))}
          >
            <ToggleButton id="on">{copy.on}</ToggleButton>
            <ToggleButton id="off">{copy.off}</ToggleButton>
          </ToggleButtonGroup>
        </div>
      </div>
      <footer className="shell-modal-footer">
        <Button className="shell-button" onPress={restore}>
          {copy.defaults}
        </Button>
        <Button className="shell-button shell-primary" onPress={onClose}>
          {copy.close}
        </Button>
      </footer>
    </ShellDialog>
  );
}
