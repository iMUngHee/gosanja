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

export function SnapshotOpen({
  copy,
  files,
  folder,
  openUrl,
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
              <StatePanel
                heading="h1"
                title={copy.choosePrompt}
                reason={copy.drop}
              >
                <div className="shell-open-actions shell-snapshot-actions">
                  <Button
                    className="shell-button shell-primary"
                    onPress={files}
                  >
                    {copy.openFile}
                  </Button>
                  <Button className="shell-button" onPress={folder}>
                    {copy.openFolder}
                  </Button>
                  <Button className="shell-button" onPress={openUrl}>
                    {copy.openUrl}
                  </Button>
                </div>
              </StatePanel>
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
