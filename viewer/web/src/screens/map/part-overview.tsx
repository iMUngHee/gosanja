import { useEffect, useState, type ReactNode } from "react";
import type {
  MapKey,
  MapReply,
  MapRequest,
  MapSelectionKey,
} from "../../../bindings/gosanja_web.js";
import type { Send } from "../../data/browser-worker.ts";
import { useDisplay } from "../../i18n/display-text.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";
import { FileIcon } from "../../icons/file-icon.tsx";
import { policyMarks } from "./policy-marks.ts";

export type PartSubject = Extract<
  MapSelectionKey,
  { kind: "file" | "boundary" }
>;
type Parts = Extract<MapReply, { kind: "parts" }>;
export type OpenPart = { incoming: boolean; part: MapKey };
type Part = Parts["incoming"][number];

const SHORT_LIST = 5;

function samePart(left: MapKey, right: MapKey) {
  return JSON.stringify(left) === JSON.stringify(right);
}

/** The kind of part a selection is, as the copy addresses it. */
function partKind(subject: PartSubject) {
  if (subject.kind === "file") return "file";
  return subject.scope.kind === "policy-module" ? "module" : "folder";
}

/**
 * What a selection exchanges with the modules and folders around it.
 *
 * The last answer about the same selection stays until the filters' own answer arrives.
 */
export function useParts(
  send: Send,
  subject: PartSubject | undefined,
  {
    scope,
    policy_rule,
    roles,
    hide_tests,
  }: Pick<MapRequest, "scope" | "policy_rule" | "roles" | "hide_tests">,
) {
  const key = JSON.stringify([subject, scope, policy_rule]);
  const basis = JSON.stringify([key, roles, hide_tests]);
  const [answer, setAnswer] = useState<{
    key: string;
    basis: string;
    parts?: Parts;
  }>();
  useEffect(() => {
    if (!subject) return;
    let current = true;
    void send({
      kind: "map",
      query: {
        scope,
        policy_rule,
        roles,
        hide_tests,
        action: { kind: "parts", selection: subject },
      },
    })
      .then((reply) => {
        if (current && reply.kind === "map" && reply.result.kind === "parts")
          setAnswer({ key, basis, parts: reply.result });
      })
      .catch(() => {
        if (current) setAnswer({ key, basis });
      });
    return () => {
      current = false;
    };
  }, [send, basis]);
  return {
    key,
    parts: subject && answer?.key === key ? answer.parts : undefined,
    unavailable: !!subject && answer?.basis === basis && !answer.parts,
  };
}

/** The part that holds a selection, unless the selection is that whole part. */
export function homeOf(parts?: Parts, subject?: PartSubject) {
  const home = parts?.home;
  if (!home || subject?.kind !== "boundary") return home;
  const { scope } = subject;
  const whole =
    (home.kind === "policy-module" &&
      scope.kind === "policy-module" &&
      home.name === scope.name) ||
    (home.kind === "directory" &&
      scope.kind === "directory" &&
      home.path === scope.path);
  return whole ? undefined : home;
}

function usePartName() {
  const copy = useMapCopy();
  return (key: MapKey) =>
    key.kind === "policy-module"
      ? key.name
      : key.kind === "definition"
        ? key.token
        : key.path === "."
          ? copy.rootFolder
          : key.path;
}

/** Leads from a file or folder up to the module or folder that holds it. */
export function HomePart({
  home,
  open,
}: {
  home: MapKey;
  open: (part: MapKey) => void;
}) {
  const copy = useMapCopy();
  const name = usePartName()(home);
  const kind =
    home.kind === "policy-module" ? copy.homeModule : copy.homeFolder;
  return (
    <button
      type="button"
      className="map-home-part"
      aria-label={`${kind} ${name}`}
      title={`${kind} ${name}`}
      onClick={() => open(home)}
    >
      <FileIcon path={name} directory />
      <span className="map-home-kind">{kind}</span>
      <strong>{name}</strong>
      <span aria-hidden="true">↑</span>
    </button>
  );
}

/** The role of one part, who uses it and what it relies on, with the evidence of each. */
export function PartOverview({
  subject,
  parts,
  opened,
  toggle,
  openPart,
  evidence,
}: {
  subject: PartSubject;
  parts: Parts;
  opened?: OpenPart;
  toggle: (part?: OpenPart) => void;
  openPart: (part: MapKey) => void;
  evidence: ReactNode;
}) {
  const copy = useMapCopy();
  const partName = usePartName();
  const kind = partKind(subject);
  const home = homeOf(parts, subject);
  return (
    <>
      {parts.description && (
        <p className="map-part-role">
          {home && <strong>{partName(home)} </strong>}
          {parts.description}
        </p>
      )}
      {([true, false] as const).map((incoming) => (
        <PartList
          key={String(incoming)}
          title={incoming ? copy.partUsers[kind] : copy.partReliance[kind]}
          rows={incoming ? parts.incoming : parts.outgoing}
          opened={opened?.incoming === incoming ? opened.part : undefined}
          toggle={(part) => toggle(part && { incoming, part })}
          openPart={openPart}
          evidence={evidence}
        />
      ))}
    </>
  );
}

function PartList({
  title,
  rows,
  opened,
  toggle,
  openPart,
  evidence,
}: {
  title: string;
  rows: Part[];
  opened?: MapKey;
  toggle: (part?: MapKey) => void;
  openPart: (part: MapKey) => void;
  evidence: ReactNode;
}) {
  const { formatNumber } = useDisplay();
  const copy = useMapCopy();
  const [showAll, setShowAll] = useState(false);
  // A filter can move the opened part down the list, but not out of sight.
  const openedRow = opened
    ? rows.findIndex((row) => samePart(opened, row.part))
    : -1;
  const shown = showAll ? rows.length : Math.max(SHORT_LIST, openedRow + 1);
  return (
    <section aria-label={title}>
      <h3>{title}</h3>
      {rows.length ? (
        <ul className="map-evidence-rows map-part-rows">
          {rows.slice(0, shown).map((row) => {
            const active = !!opened && samePart(opened, row.part);
            return (
              <li key={JSON.stringify(row.part)}>
                <PartRow
                  row={row}
                  active={active}
                  toggle={() => toggle(active ? undefined : row.part)}
                />
                {active && (
                  <div className="map-neighbor-evidence">
                    {row.description && (
                      <p className="map-part-role">{row.description}</p>
                    )}
                    <button
                      type="button"
                      className="map-open-part"
                      onClick={() => openPart(row.part)}
                    >
                      {
                        copy.openPart[
                          row.part.kind === "file"
                            ? "file"
                            : row.part.kind === "policy-module"
                              ? "module"
                              : "folder"
                        ]
                      }
                    </button>
                    {evidence}
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      ) : (
        <p className="map-part-none">{copy.noRecordedReferences}</p>
      )}
      {rows.length > SHORT_LIST && (
        <button
          type="button"
          className="map-more-dependencies"
          aria-expanded={showAll}
          onClick={() => setShowAll(!showAll)}
        >
          {showAll
            ? copy.showFewerDependencies
            : copy.showAllParts(formatNumber(rows.length))}
        </button>
      )}
    </section>
  );
}

function PartRow({
  row: { part, names, definitions, references, verdict },
  active,
  toggle,
}: {
  row: Part;
  active: boolean;
  toggle: () => void;
}) {
  const { formatNumber } = useDisplay();
  const copy = useMapCopy();
  const name = usePartName()(part);
  const counts =
    copy.cardDefinitionCount(formatNumber(definitions)) +
    " · " +
    copy.siteCount(formatNumber(references));
  const rule = verdict && copy.policyVerdict[verdict];
  const more = definitions - names.length;
  const { mark, color } = verdict ? policyMarks[verdict] : {};
  return (
    <button
      type="button"
      aria-expanded={active}
      aria-label={[name, rule, counts].filter(Boolean).join(" · ")}
      onClick={toggle}
    >
      <FileIcon path={name} directory={part.kind !== "file"} />
      <span>
        {name}
        {rule && (
          <small
            className="map-part-verdict"
            style={{ color: `var(${color})` }}
          >
            {mark} {rule}
          </small>
        )}
        <small className="map-part-names">
          {names.join(", ")}
          {more > 0 && " " + copy.moreNames(formatNumber(more))}
        </small>
      </span>
      <small>{counts}</small>
      <span aria-hidden="true">{active ? "▾" : "▸"}</span>
    </button>
  );
}
