import { useRef, useState } from "react";
import { Button } from "react-aria-components";
import {
  directoryPicker,
  localFiles,
  remoteSnapshotInput,
  type SnapshotInput,
} from "../../data/input.js";
import { ShellDialog } from "../../ui/shell-dialog.js";

export function SummaryPicker({
  open,
  korean,
  recent,
  onClose,
  onChoose,
}: {
  open: boolean;
  korean: boolean;
  recent?: { name: string; input: SnapshotInput };
  onClose: () => void;
  onChoose: (input: SnapshotInput) => void;
}) {
  const [address, setAddress] = useState("");
  const [invalid, setInvalid] = useState(false);
  const file = useRef<HTMLInputElement>(null);
  const folder = useRef<HTMLInputElement>(null);
  const t = (ko: string, en: string) => (korean ? ko : en);
  const title = t("비교할 스냅샷 고르기", "Choose a snapshot to compare");
  function choose(input: SnapshotInput) {
    setInvalid(false);
    onClose();
    onChoose(input);
  }
  function selected(input: HTMLInputElement) {
    if (input.files?.length) choose({ files: localFiles(input.files) });
    input.value = "";
  }
  return (
    <ShellDialog title={title} variant="url" isOpen={open} onClose={onClose}>
      <div className="summary-picker">
        <h2>{title}</h2>
        {recent && (
          <Button onPress={() => choose(recent.input)} autoFocus>
            {recent.name} ·{" "}
            {t("이전에 선택한 스냅샷", "Last selected snapshot")}
          </Button>
        )}
        <input
          type="file"
          hidden
          ref={file}
          multiple
          aria-label={t("이전 스냅샷 파일", "Previous snapshot file")}
          onChange={(event) => selected(event.currentTarget)}
        />
        <input
          type="file"
          hidden
          ref={(input) => {
            folder.current = input;
            if (input) directoryPicker(input);
          }}
          multiple
          aria-label={t("이전 스냅샷 폴더", "Previous snapshot folder")}
          onChange={(event) => selected(event.currentTarget)}
        />
        <div className="summary-picker-actions">
          <Button onPress={() => file.current?.click()} autoFocus={!recent}>
            {t("파일 고르기", "Choose file")}
          </Button>
          <Button onPress={() => folder.current?.click()}>
            {t("폴더 고르기", "Choose folder")}
          </Button>
        </div>
        <form
          onSubmit={(event) => {
            event.preventDefault();
            try {
              choose(remoteSnapshotInput(address, document.baseURI));
            } catch {
              setInvalid(true);
            }
          }}
        >
          <label htmlFor="summary-snapshot-address">
            {t("스냅샷 주소", "Snapshot address")}
          </label>
          <div className="summary-picker-actions">
            <input
              id="summary-snapshot-address"
              value={address}
              onChange={(event) => {
                setAddress(event.currentTarget.value);
                setInvalid(false);
              }}
              aria-invalid={invalid}
              required
            />
            <Button type="submit">{t("주소로 열기", "Open address")}</Button>
          </div>
          {invalid && (
            <p role="alert">
              {t("스냅샷 주소를 확인해 주세요.", "Check the snapshot address.")}
            </p>
          )}
        </form>
      </div>
    </ShellDialog>
  );
}
