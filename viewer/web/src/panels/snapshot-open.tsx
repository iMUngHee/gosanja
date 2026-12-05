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
  problem,
  details,
  retry,
  cancel,
  message,
  completed,
  maximum,
  retaining,
  cause,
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
  problem: boolean;
  details?: ReactNode;
  retry: () => void;
  cancel: () => void;
  message?: string;
  completed?: number;
  maximum?: number;
  retaining?: boolean;
  cause?: string;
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
          <>
            <div className="shell-loading-preview" aria-hidden="true">
              <span />
              <span />
              <span />
            </div>
            <h1>{copy.opening}</h1>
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
            {message && <p role="status">{message}</p>}
            <Button className="shell-button" onPress={cancel}>
              {copy.cancel}
            </Button>
          </>
        ) : problem ? (
          <>
            <span className="shell-entry-mark shell-error-mark">
              <AtlasIcon name="warning" />
            </span>
            <h1>{copy.failure}</h1>
            {cause && <p role="status">{cause}</p>}
            {details}
            <Button className="shell-button shell-primary" onPress={retry}>
              {copy.retry}
            </Button>
            <div className="shell-open-actions shell-alternate-open">
              <Button className="shell-text-button" onPress={files}>
                {copy.openFile}
              </Button>
              <Button className="shell-text-button" onPress={folder}>
                {copy.openFolder}
              </Button>
              <Button className="shell-text-button" onPress={openUrl}>
                {copy.openUrl}
              </Button>
            </div>
            {retaining && (
              <Button className="shell-text-button" onPress={cancel}>
                {copy.close}
              </Button>
            )}
          </>
        ) : (
          <>
            <div
              className={
                dragging ? "shell-drop-target active" : "shell-drop-target"
              }
            >
              <span className="shell-entry-mark">
                <AtlasIcon name="upload" />
              </span>
              <h1>{copy.openSnapshot}</h1>
              <p>{copy.drop}</p>
              <div className="shell-open-actions">
                <Button className="shell-button shell-primary" onPress={files}>
                  {copy.openFile}
                </Button>
                <Button className="shell-button" onPress={folder}>
                  {copy.openFolder}
                </Button>
                <Button className="shell-button" onPress={openUrl}>
                  {copy.openUrl}
                </Button>
              </div>
            </div>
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
