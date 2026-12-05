import { useState } from "react";
import type { CompareProfile } from "../../../bindings/gosanja_web.js";
import {
  baseUrl,
  directoryPicker,
  localFiles,
  problemFrom,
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
  ComparisonInput,
  ComparisonProgress,
} from "../../data/compare/input.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";

type Props = {
  submit: (
    input: ComparisonInput,
    profile?: CompareProfile,
    revisions?: RevisionIds,
  ) => Promise<void>;
  progress?: ComparisonProgress;
  problem?: Problem;
  onCancel?: () => void;
};

const roles = ["old", "new", "diff"] as const;
const maximumProfileBytes = 1024 * 1024;

export function CompareOpen({ submit, progress, problem, onCancel }: Props) {
  const { labels, number } = useCompareText();
  const { messages } = useDisplay();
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
      <details>
        <summary>{labels.expectedRevisions}</summary>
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
      </details>
      {invalidRevisions && <p role="alert">{labels.invalidRevisions}</p>}
      <button type="submit" disabled={pending}>
        {labels.open}
      </button>
      {onCancel && (
        <button type="button" disabled={pending} onClick={onCancel}>
          {messages.cancel}
        </button>
      )}
      {incomplete && <p role="alert">{labels.comparisonRequired}</p>}
      {invalidProfile && <p role="alert">{labels.invalidProfile}</p>}
      {(localProblem ?? problem) && (
        <ProblemNotice problem={(localProblem ?? problem)!} />
      )}
      {pending && progress && (
        <p role="status">
          {labels.loading} · {titles[progress.role]} · {progress.file} ·{" "}
          {number.format(progress.index + 1)}/{number.format(progress.count)}
        </p>
      )}
    </form>
  );
}
