import type { DragEvent, ReactNode } from "react";
import {
  Button,
  Heading,
  Input,
  Label,
  ProgressBar,
  TextField,
} from "react-aria-components";
import type { ShellCopy } from "../i18n/shell-copy.ts";
import { AtlasIcon } from "../icons/icons.tsx";
import { ShellDialog } from "../ui/shell-dialog.tsx";
import { StatePanel } from "../ui/notice.tsx";
import "./snapshot-open.css";

function ExampleMap() {
  return (
    <svg className="example-map" viewBox="0 0 280 130" aria-hidden="true">
      <g fill="none" stroke="var(--indigo)" strokeWidth="1.5">
        <path d="M140 44v10q0 8-8 8H82q-8 0-8 8v16m66-32q0 8 8 8h50q8 0 8 8v16" />
        <circle cx="140" cy="62" r="3" fill="var(--indigo)" />
      </g>
      {[
        { x: 90, y: 12, label: "src", accent: "var(--map-kind-directory)" },
        { x: 24, y: 86, label: "lib.rs", accent: "var(--map-kind-file)" },
        { x: 156, y: 86, label: "views.rs", accent: "var(--map-kind-file)" },
      ].map(({ x, y, label, accent }) => (
        <g key={label} transform={`translate(${x} ${y})`}>
          <rect
            width="100"
            height="32"
            rx="5"
            fill="var(--map-card)"
            stroke="var(--quiet)"
          />
          <rect x="9" y="12" width="8" height="8" rx="2" fill={accent} />
          <text x="25" y="20" fill="var(--text)">
            {label}
          </text>
        </g>
      ))}
    </svg>
  );
}

export function SnapshotOpen({
  copy,
  files,
  folder,
  openUrl,
  openExample,
  recents,
  dragging,
  onDrag,
  onDrop,
  busy,
  notice,
  retry,
  cancel,
  message,
  completed,
  maximum,
  retaining,
}: {
  copy: ShellCopy;
  files: () => void;
  folder: () => void;
  openUrl: () => void;
  openExample: () => void;
  recents: readonly {
    label: string;
    detail: string;
    kind: "url" | "file" | "folder";
    open: () => void;
  }[];
  dragging: boolean;
  onDrag: (dragging: boolean) => void;
  onDrop: (data: DataTransfer) => void;
  busy: boolean;
  notice?: ReactNode;
  retry: () => void;
  cancel: () => void;
  message?: string;
  completed?: number;
  maximum?: number;
  retaining?: boolean;
}) {
  const drop = (event: DragEvent<HTMLElement>) => {
    event.preventDefault();
    event.stopPropagation();
    onDrag(false);
    onDrop(event.dataTransfer);
  };
  return (
    <main
      className="shell-open-page"
      onDragOver={(event) => {
        event.preventDefault();
        if (!busy) onDrag(true);
      }}
      onDragLeave={() => onDrag(false)}
      onDrop={drop}
    >
      <section className="shell-open-card" aria-label={copy.openSnapshot}>
        {busy ? (
          <StatePanel heading="h1" title={copy.opening}>
            {message && (
              <p className="viewer-state-reason" role="status">
                {message}
              </p>
            )}
            <ProgressBar
              className="shell-load-progress"
              minValue={0}
              maxValue={maximum}
              value={completed}
              isIndeterminate={maximum === undefined}
              aria-label={message ?? copy.opening}
            >
              {({ percentage }) => (
                <span
                  style={
                    percentage === undefined
                      ? undefined
                      : { width: percentage + "%" }
                  }
                />
              )}
            </ProgressBar>
            <Button className="shell-button" onPress={cancel}>
              {copy.cancel}
            </Button>
          </StatePanel>
        ) : notice ? (
          <StatePanel heading="h1" title={copy.failure}>
            {notice}
            <Button className="shell-button shell-primary" onPress={retry}>
              {copy.retry}
            </Button>
            <div className="shell-open-actions shell-snapshot-actions">
              <Button className="shell-button" onPress={files}>
                {copy.openFile}
              </Button>
              <Button className="shell-button" onPress={folder}>
                {copy.openFolder}
              </Button>
              <Button className="shell-button" onPress={openUrl}>
                {copy.openUrl}
              </Button>
            </div>
            {retaining && (
              <Button className="shell-text-button" onPress={cancel}>
                {copy.close}
              </Button>
            )}
          </StatePanel>
        ) : (
          <>
            <section
              className={
                dragging ? "shell-drop-target active" : "shell-drop-target"
              }
            >
              <div className="snapshot-choices">
                <h1>{copy.openSnapshot}</h1>
                <p>{copy.drop}</p>
                <Button className="shell-button shell-primary" onPress={files}>
                  <AtlasIcon name="open" />
                  {copy.openFile}
                </Button>
                <Button className="shell-button" onPress={folder}>
                  <AtlasIcon name="folder" />
                  {copy.openFolder}
                </Button>
                <Button className="shell-text-button" onPress={openUrl}>
                  <AtlasIcon name="reference" />
                  {copy.openUrl}
                </Button>
              </div>
              <Button
                className="snapshot-example"
                onPress={openExample}
                aria-label={copy.openExample}
                aria-description={copy.exampleHint}
              >
                <ExampleMap />
                <span className="example-label">
                  {copy.openExample}
                  <AtlasIcon name="forward" />
                </span>
                <span className="example-hint">{copy.exampleHint}</span>
              </Button>
            </section>
            {!!recents.length && (
              <div className="shell-recent">
                <h2>{copy.recents}</h2>
                {recents.map(({ label, detail, kind, open }, index) => (
                  <Button
                    className="shell-text-button"
                    key={index}
                    onPress={open}
                  >
                    <AtlasIcon
                      name={
                        kind === "folder"
                          ? "folder"
                          : kind === "file"
                            ? "file"
                            : "reference"
                      }
                    />
                    <strong>{label}</strong>
                    <small>{detail}</small>
                  </Button>
                ))}
              </div>
            )}
          </>
        )}
      </section>
    </main>
  );
}

export function SnapshotUrl({
  copy,
  open,
  onClose,
  url,
  setUrl,
  submit,
  confirmation,
}: {
  copy: ShellCopy;
  open: boolean;
  onClose: () => void;
  url: string;
  setUrl: (url: string) => void;
  submit: () => void;
  confirmation?: string;
}) {
  return (
    <ShellDialog
      title={copy.remoteHeading}
      variant="url"
      isOpen={open}
      onClose={onClose}
    >
      <header className="shell-modal-header">
        <Heading slot="title">{copy.remoteHeading}</Heading>
      </header>
      <form
        className="shell-url-form"
        onSubmit={(event) => {
          event.preventDefault();
          if (url.trim()) submit();
        }}
      >
        {confirmation && <p role="status">{confirmation}</p>}
        <TextField value={url} onChange={setUrl}>
          <Label className="shell-visually-hidden">
            {copy.remotePlaceholder}
          </Label>
          <Input
            autoFocus
            autoComplete="off"
            placeholder={copy.remotePlaceholder}
          />
        </TextField>
        <div className="shell-modal-footer">
          <Button className="shell-button" onPress={onClose}>
            {copy.cancel}
          </Button>
          <Button
            className="shell-button shell-primary"
            type="submit"
            isDisabled={!url.trim()}
          >
            {copy.open}
          </Button>
        </div>
      </form>
    </ShellDialog>
  );
}
