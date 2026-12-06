import { useState } from "react";
import type { CompareProfile } from "../../../bindings/gosanja_web.js";
import {
  baseUrl,
  directoryPicker,
  localFiles,
  problemFrom,
  remoteSnapshotInput,
  type Input,
  type Problem,
} from "../../data/input.ts";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import { useDisplay } from "../../i18n/display-text.ts";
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
  needsInput,
}: Props) {
  const { labels, number } = useCompareText();
  const { messages } = useDisplay();
  const [legacy, setLegacy] = useState(false);
  const [showRevisions, setShowRevisions] = useState(false);
  const [address, setAddress] = useState("");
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

  const feedback = (
    <>
      {(localProblem ?? problem) && (
        <ProblemNotice problem={(localProblem ?? problem)!} />
      )}
      {pending && progress && (
        <p role="status">
          {labels.loading} · {progress.file} ·{" "}
          {progress.download
            ? labels.downloadedBytes(
                number.format(progress.bytes),
                progress.total === undefined
                  ? undefined
                  : number.format(progress.total),
              )
            : `${titles[progress.role]} · ${number.format(progress.index + 1)}/${number.format(progress.count)}`}
        </p>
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
        {choosePrevious && (
          <button type="button" onClick={choosePrevious}>
            {labels.paired.choosePrevious}
          </button>
        )}
        <p>{labels.comparisonDrop}</p>
        <label className="file-button">
          {labels.comparisonBundleFile}
          <input
            type="file"
            accept=".gj,application/zip"
            disabled={pending}
            onChange={(event) => {
              pickFile(event.currentTarget.files);
              event.currentTarget.value = "";
            }}
          />
        </label>
        <label>
          {labels.comparisonBundleAddress}
          <input
            value={address}
            inputMode="url"
            disabled={pending}
            onChange={(event) => setAddress(event.currentTarget.value)}
          />
        </label>
        <button type="submit" disabled={pending}>
          {labels.openComparisonBundle}
        </button>
        <button
          type="button"
          disabled={pending}
          onClick={() => setLegacy(true)}
        >
          {labels.legacyComparisonInputs}
        </button>
        {(pending || canReturn) && (
          <button type="button" onClick={onCancel}>
            {messages.cancel}
          </button>
        )}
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
      <button type="button" disabled={pending} onClick={() => setLegacy(false)}>
        {labels.singleComparisonInput}
      </button>
      {roles.map((role) => (
        <fieldset key={role} disabled={pending}>
          <legend>{titles[role]}</legend>
          <label className="file-button">
            {labels.chooseFolder}
            <input
              type="file"
              aria-label={labels.chooseFolder}
              ref={directoryPicker}
              multiple
              onChange={(event) => {
                const files = localFiles(event.currentTarget.files ?? []);
                setFolders((previous) => ({
                  ...previous,
                  [role]: files.length ? { files } : undefined,
                }));
                setUrls((previous) => ({ ...previous, [role]: "" }));
              }}
            />
          </label>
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
      <label className="file-button">
        {labels.profile}
        <input
          type="file"
          aria-label={labels.profile}
          accept=".json,application/json"
          disabled={pending}
          onChange={(event) => setProfile(event.currentTarget.files?.[0])}
        />
      </label>
      {profile && <small role="status">{profile.name}</small>}
      <button
        type="button"
        aria-expanded={showRevisions}
        disabled={pending}
        onClick={() => setShowRevisions((shown) => !shown)}
      >
        {labels.expectedRevisions}
      </button>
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
      <button type="submit" disabled={pending}>
        {labels.open}
      </button>
      {(pending || canReturn) && (
        <button type="button" onClick={onCancel}>
          {messages.cancel}
        </button>
      )}
      {incomplete && <p role="alert">{labels.comparisonRequired}</p>}
      {invalidProfile && <p role="alert">{labels.invalidProfile}</p>}
      {feedback}
    </form>
  );
}
