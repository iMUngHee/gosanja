import { useId, useState } from "react";
import { Button, FileTrigger } from "react-aria-components";
import type { CompareProfile } from "../../../bindings/gosanja_web.js";
import {
  baseUrl,
  localFiles,
  problemFrom,
  remoteSnapshotInput,
  type Input,
  type Problem,
} from "../../data/input.ts";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import { StatePanel } from "../../ui/notice.tsx";
import { useDisplay } from "../../i18n/display-text.ts";
import { shellCopy } from "../../i18n/shell-copy.ts";
import type {
  BundleRole,
  RevisionIds,
} from "../../data/compare/commit-evidence.ts";
import type {
  ComparisonFile,
  ComparisonInput,
  ComparisonProgress,
} from "../../data/compare/input.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";

type Props = {
  submit: (
    input: ComparisonFile | ComparisonInput,
    profile?: CompareProfile,
    revisions?: RevisionIds,
  ) => Promise<void>;
  progress?: ComparisonProgress;
  problem?: Problem;
  onCancel: () => void;
  canReturn: boolean;
  choosePrevious?: () => void;
  currentSnapshotName?: string;
  needsInput?: boolean;
};

const roles = ["old", "new", "diff"] as const;
const maximumProfileBytes = 1024 * 1024;

export function CompareOpen({
  submit,
  progress,
  problem,
  onCancel,
  canReturn,
  choosePrevious,
  currentSnapshotName,
  needsInput,
}: Props) {
  const { labels, locale, number } = useCompareText();
  const { messages } = useDisplay();
  const [legacy, setLegacy] = useState(false);
  const [showRevisions, setShowRevisions] = useState(false);
  const [address, setAddress] = useState("");
  const addressId = useId();
  const [lastFile, setLastFile] = useState<File>();
  const [missingBundle, setMissingBundle] = useState(false);
  const [folders, setFolders] = useState<Partial<Record<BundleRole, Input>>>(
    {},
  );
  const [urls, setUrls] = useState<Record<BundleRole, string>>({
    old: "",
    new: "",
    diff: "",
  });
  const [profile, setProfile] = useState<File>();
  const [revisionIds, setRevisionIds] = useState<RevisionIds>({
    old: "",
    new: "",
  });
  const [invalidRevisions, setInvalidRevisions] = useState(false);
  const [pending, setPending] = useState(false);
  const [localProblem, setLocalProblem] = useState<Problem>();
  const [invalidProfile, setInvalidProfile] = useState(false);
  const [incomplete, setIncomplete] = useState(false);
  const titles = {
    old: labels.oldSnapshot,
    new: labels.newSnapshot,
    diff: labels.diff,
  };

  async function openFile(input: ComparisonFile) {
    setLastFile("file" in input ? input.file : undefined);
    setMissingBundle(false);
    setLocalProblem(undefined);
    setPending(true);
    try {
      await submit(input);
    } finally {
      setPending(false);
    }
  }

  function pickFile(files: FileList | undefined | null) {
    const file = files?.length === 1 ? files[0] : undefined;
    if (!file || !/\.gj$/i.test(file.name)) {
      setMissingBundle(true);
      return;
    }
    void openFile({ file });
  }

  function openAddress() {
    setLastFile(undefined);
    setLocalProblem(undefined);
    setMissingBundle(false);
    if (!address.trim()) {
      setMissingBundle(true);
      return;
    }
    try {
      const input = remoteSnapshotInput(address.trim(), document.baseURI);
      if (!("bundleUrl" in input)) {
        setMissingBundle(true);
        return;
      }
      void openFile({ url: input.bundleUrl });
    } catch (error) {
      setLocalProblem(problemFrom(error, "readUrlFailed"));
    }
  }

  const openProblem = localProblem ?? problem;
  const retry = !legacy && openProblem && (lastFile || address.trim());
  const feedback = (
    <>
      {openProblem && (
        <StatePanel title={labels.comparisonOpenFailed}>
          <ProblemNotice problem={openProblem} contextInDetails />
          {retry && (
            <Button
              className="shell-button shell-primary"
              isDisabled={pending}
              onPress={() => {
                if (lastFile) void openFile({ file: lastFile });
                else openAddress();
              }}
            >
              {shellCopy[locale].retry}
            </Button>
          )}
        </StatePanel>
      )}
      {pending && progress && (
        <div role="status">
          <StatePanel
            title={labels.loading}
            reason={[
              progress.file,
              progress.download
                ? labels.downloadedBytes(
                    number.format(progress.bytes),
                    progress.total === undefined
                      ? undefined
                      : number.format(progress.total),
                  )
                : `${titles[progress.role]} · ${number.format(progress.index + 1)}/${number.format(progress.count)}`,
            ].join(" · ")}
          />
        </div>
      )}
    </>
  );

  if (!legacy) {
    return (
      <form
        className="compare-open"
        onSubmit={(event) => {
          event.preventDefault();
          openAddress();
        }}
        onDragOver={(event) => {
          if (event.dataTransfer.types.includes("Files"))
            event.preventDefault();
        }}
        onDrop={(event) => {
          event.preventDefault();
          event.stopPropagation();
          if (!pending) pickFile(event.dataTransfer.files);
        }}
      >
        <h1>{labels.title}</h1>
        {needsInput && <p role="status">{labels.paired.reselect}</p>}
        {choosePrevious && currentSnapshotName && (
          <p className="compare-current-snapshot">
            {labels.currentSnapshot} · {currentSnapshotName}
          </p>
        )}
        <p>{labels.comparisonDrop}</p>
        <div className="shell-open-actions">
          {choosePrevious && (
            <Button
              className={retry ? "shell-button" : "shell-button shell-primary"}
              onPress={choosePrevious}
            >
              {labels.paired.choosePrevious}
            </Button>
          )}
          <FileTrigger
            acceptedFileTypes={[".gj", "application/zip"]}
            onSelect={pickFile}
          >
            <Button
              className={
                choosePrevious || retry
                  ? "shell-button"
                  : "shell-button shell-primary"
              }
              isDisabled={pending}
            >
              {labels.comparisonBundleFile}
            </Button>
          </FileTrigger>
        </div>
        <div className="compare-address">
          <label htmlFor={addressId}>{labels.comparisonBundleAddress}</label>
          <input
            id={addressId}
            value={address}
            inputMode="url"
            disabled={pending}
            onChange={(event) => setAddress(event.currentTarget.value)}
          />
          <Button className="shell-button" type="submit" isDisabled={pending}>
            {labels.openComparisonBundle}
          </Button>
        </div>
        <div className="shell-open-actions">
          <Button
            className="shell-button"
            isDisabled={pending}
            onPress={() => setLegacy(true)}
          >
            {labels.legacyComparisonInputs}
          </Button>
          {(pending || canReturn) && (
            <Button className="shell-button" onPress={onCancel}>
              {messages.cancel}
            </Button>
          )}
        </div>
        {missingBundle && <p role="alert">{labels.comparisonFileRequired}</p>}
        {feedback}
      </form>
    );
  }

  const open = async () => {
    setInvalidProfile(false);
    setLocalProblem(undefined);
    setInvalidRevisions(false);
    const input: Partial<ComparisonInput> = {};
    try {
      for (const role of roles) {
        const url = urls[role].trim();
        input[role] = url
          ? { base: baseUrl(url, location.origin).href }
          : folders[role];
      }
    } catch (error) {
      setLocalProblem(problemFrom(error, "readUrlFailed"));
      return;
    }
    if (!input.old || !input.new || !input.diff) {
      setIncomplete(true);
      return;
    }
    setIncomplete(false);
    const before = revisionIds.old.trim();
    const after = revisionIds.new.trim();
    const revisions =
      before || after
        ? { old: before.toLowerCase(), new: after.toLowerCase() }
        : undefined;
    const oid = /^(?:[a-f0-9]{40}|[a-f0-9]{64})$/;
    if (
      revisions &&
      (!oid.test(revisions.old) ||
        !oid.test(revisions.new) ||
        before.length !== after.length)
    ) {
      setInvalidRevisions(true);
      return;
    }
    let options: CompareProfile | undefined;
    if (profile) {
      try {
        if (profile.size > maximumProfileBytes) throw new RangeError();
        // The session validates profile fields before building the comparison.
        options = JSON.parse(await profile.text()) as CompareProfile;
        if (!options || Array.isArray(options) || typeof options !== "object")
          throw new TypeError();
      } catch {
        setInvalidProfile(true);
        return;
      }
    }
    setPending(true);
    try {
      await submit(
        { old: input.old, new: input.new, diff: input.diff },
        options,
        revisions,
      );
    } finally {
      setPending(false);
    }
  };

  return (
    <form
      className="compare-open"
      onSubmit={(event) => {
        event.preventDefault();
        void open();
      }}
    >
      <h1>{labels.title}</h1>
      <Button
        className="shell-button"
        isDisabled={pending}
        onPress={() => setLegacy(false)}
      >
        {labels.singleComparisonInput}
      </Button>
      {roles.map((role) => (
        <fieldset key={role} disabled={pending}>
          <legend>{titles[role]}</legend>
          <FileTrigger
            acceptDirectory
            allowsMultiple
            onSelect={(selection) => {
              const files = localFiles(selection ?? []);
              setFolders((previous) => ({
                ...previous,
                [role]: files.length ? { files } : undefined,
              }));
              setUrls((previous) => ({ ...previous, [role]: "" }));
            }}
          >
            <Button className="shell-button" isDisabled={pending}>
              {labels.chooseFolder}
            </Button>
          </FileTrigger>
          {folders[role] && (
            <small role="status">{labels.folderSelected}</small>
          )}
          <label>
            {labels.orUrl}
            <input
              value={urls[role]}
              inputMode="url"
              onInput={(event) => {
                const value = event.currentTarget.value;
                setUrls((previous) => ({ ...previous, [role]: value }));
              }}
            />
          </label>
        </fieldset>
      ))}
      <FileTrigger
        acceptedFileTypes={[".json", "application/json"]}
        onSelect={(files) => setProfile(files?.[0])}
      >
        <Button className="shell-button" isDisabled={pending}>
          {labels.profile}
        </Button>
      </FileTrigger>
      {profile && <small role="status">{profile.name}</small>}
      <Button
        className="shell-button"
        aria-expanded={showRevisions}
        isDisabled={pending}
        onPress={() => setShowRevisions((shown) => !shown)}
      >
        {labels.expectedRevisions}
      </Button>
      {showRevisions && (
        <div>
          {(["old", "new"] as const).map((side) => (
            <label key={side}>
              {labels[side]}
              <input
                type="text"
                value={revisionIds[side]}
                disabled={pending}
                autoComplete="off"
                onInput={(event) => {
                  const value = event.currentTarget.value;
                  setRevisionIds((prior) => ({ ...prior, [side]: value }));
                }}
              />
            </label>
          ))}
        </div>
      )}
      {invalidRevisions && <p role="alert">{labels.invalidRevisions}</p>}
      <Button
        className="shell-button shell-primary"
        type="submit"
        isDisabled={pending}
      >
        {labels.open}
      </Button>
      {(pending || canReturn) && (
        <Button className="shell-button" onPress={onCancel}>
          {messages.cancel}
        </Button>
      )}
      {incomplete && <p role="alert">{labels.comparisonRequired}</p>}
      {invalidProfile && <p role="alert">{labels.invalidProfile}</p>}
      {feedback}
    </form>
  );
}
