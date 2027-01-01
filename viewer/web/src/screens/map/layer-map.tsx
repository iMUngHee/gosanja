import { problemFrom, type Problem } from "../../data/input.ts";
import { ProblemNotice } from "../../panels/problem-notice.tsx";
import type { Send } from "../../data/browser-worker.ts";
import { useEffect, useContext, useState, useMemo, useId } from "react";
import type { MapReply } from "../../../bindings/gosanja_web.js";
import type { MapItem } from "../../map/compound-painter.ts";
import { DisplayLocale } from "../../i18n/display-text.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";
import "./layer-map.css";

type Scene = Extract<MapReply, { kind: "scene" }>;
type Flow = "incoming" | "outgoing" | "inside" | "all";

function network(hideTests: boolean, scene?: Scene) {
  const nodes =
    scene?.cards.flatMap(({ key, counts }, id) =>
      key.kind === "policy-module" && counts?.files !== 0
        ? [
            {
              id,
              name: key.name,
              files: counts?.files,
              description: scene.card_details[id]?.description,
            },
          ]
        : [],
    ) ?? [];
  const names = new Set(nodes.map((node) => node.name));
  const reported = !!scene?.directions.some((row) =>
    row.policy?.observations.some((o) => o.kind === "placed"),
  );
  const links =
    scene?.directions
      .flatMap(({ key: { from, to }, references, policy }, id) => {
        if (
          from.kind !== "policy-module" ||
          to.kind !== "policy-module" ||
          from.name === to.name ||
          !names.has(from.name) ||
          !names.has(to.name)
        )
          return [];
        const observations =
          policy?.observations.filter(
            (o) => o.kind === "placed" && (!hideTests || o.scope !== "test"),
          ) ?? [];
        const count = reported
          ? observations.reduce((sum, o) => sum + Number(o.references), 0)
          : references;
        return count > 0
          ? [
              {
                id,
                from: from.name,
                to: to.name,
                references: count,
                held: observations.some((o) => o.held),
              },
            ]
          : [];
      })
      .sort((a, b) => b.references - a.references) ?? [];
  return { nodes, links, reported };
}

type Link = ReturnType<typeof network>["links"][number];

function flow(link: Link, selected: Set<string>): Flow | undefined {
  if (!selected.size) return "all";
  if (selected.has(link.from))
    return selected.has(link.to) ? "inside" : "outgoing";
  if (selected.has(link.to)) return "incoming";
}

// Keep each name anchored while the reader redraws the boundary.
function positions(names: string[]) {
  const half = Math.ceil(names.length / 2);
  return new Map(
    names.map((name, i) => {
      const left = i < half;
      const rows = left ? half : names.length - half;
      const row = left ? i : i - half;
      const angle = Math.asin(((row + 0.5) / rows - 0.5) * 2);
      return [
        name,
        {
          left,
          x: 50 + (left ? -1 : 1) * 27 * Math.cos(angle),
          y: 50 + 43 * Math.sin(angle),
        },
      ];
    }),
  );
}

// Reserve places for modules made entirely of tests. Only their names
// contribute to the geometry, never their files, edges or totals.
function useSlots(send: Send, scene?: Scene) {
  const [problem, setProblem] = useState<Problem>();
  const [slots, setSlots] = useState<string[]>();
  const rule = scene?.active_rule;
  useEffect(() => {
    if (!rule) return;
    let current = true;
    void send({
      kind: "map",
      query: {
        scope: { kind: "snapshot" },
        policy_rule: rule,
        expanded: [],
        hide_tests: false,
        action: { kind: "scene" },
      },
    })
      .then((reply) => {
        if (current && reply.kind === "map" && reply.result.kind === "scene")
          setSlots(
            reply.result.cards.flatMap(({ key }) =>
              key.kind === "policy-module" ? [key.name] : [],
            ),
          );
      })
      .catch((error: unknown) => {
        if (current) {
          setSlots([]);
          setProblem(problemFrom(error, "snapshotFailed"));
        }
      });
    return () => {
      current = false;
    };
  }, [send, rule]);
  return { slots, problem };
}

export function LayerMap({
  send,
  hideTests,
  scene,
  pending,
  selected,
  select,
  close,
  open,
}: {
  send: Send;
  hideTests: boolean;
  scene?: Scene;
  pending: boolean;
  selected: string[];
  select: (names: string[]) => void;
  close: () => void;
  open: (item: MapItem) => void;
}) {
  const ko = useContext(DisplayLocale) === "ko";
  const t = (korean: string, english: string) => (ko ? korean : english);
  const copy = useMapCopy();
  const fmt = (value: number) => value.toLocaleString(ko ? "ko" : "en");
  const { nodes, links, reported } = useMemo(
    () => network(hideTests, scene),
    [hideTests, scene],
  );
  const { slots, problem } = useSlots(send, scene);
  const [hover, setHover] = useState<number>();
  const uid = useId();
  const chosen = new Set(selected);
  const members = nodes.filter((n) => chosen.has(n.name));
  const active = new Set(members.map((n) => n.name));
  const points = positions([
    ...new Set([...(slots ?? []), ...nodes.map((n) => n.name)]),
  ]);
  const visible = links.filter((l) => flow(l, active));
  const total = (rows: Link[]) =>
    rows.reduce((sum, l) => sum + l.references, 0);
  const groups: Record<Flow, string> = {
    all: t("레이어 간 참조", "Across layers"),
    incoming: t("밖에서 선택 영역을 참조", "Incoming"),
    outgoing: t("선택 영역이 밖을 참조", "Outgoing"),
    inside: t("선택 영역 안의 참조", "Between selected layers"),
  };
  const focus = visible.find((l) => l.id === hover);
  const largest = links[0]?.references ?? 1;
  const crossing = visible.filter((l) => flow(l, active) !== "inside");
  const related = new Set(visible.flatMap((l) => [l.from, l.to]));
  const reset = () => {
    select([]);
    setHover(undefined);
  };
  return (
    <section
      className="layer-map"
      aria-label={copy.board}
      aria-busy={pending}
      onKeyDown={(event) => {
        const { key } = event;
        if (key === "Escape") {
          event.stopPropagation();
          if (selected.length) reset();
          else close();
        }
      }}
    >
      <header>
        <h2>{copy.board}</h2>
        <code>{scene?.active_rule}</code>
        <span>
          {reported
            ? t("규칙 보고서 기준", "Rule report")
            : t("상세 지도 기준", "Detailed map")}
          {visible.some((l) => l.held)
            ? t(" · 일부 판정 보류", " · Some verdicts held")
            : ""}
        </span>
        <span>
          {t(
            `레이어 ${nodes.length}개 · 연결 ${links.length}개`,
            `${nodes.length} layers · ${links.length} links`,
          )}
        </span>
        <button type="button" disabled={!selected.length} onClick={reset}>
          {t("선택 해제", "Clear selection")}
        </button>
        <button type="button" onClick={close}>
          {t("상세 지도", "Detailed map")} ↗
        </button>
      </header>
      <div className="layer-stage">
        <div
          className="layer-chart"
          hidden={!slots}
          style={{ minHeight: Math.max(300, Math.ceil(points.size / 2) * 72) }}
        >
          <svg
            viewBox="0 0 1000 700"
            preserveAspectRatio="none"
            aria-hidden="true"
          >
            <defs>
              {Object.keys(groups).map((key) => (
                <marker
                  key={key}
                  id={uid + key}
                  className={"layer-" + key}
                  markerUnits="userSpaceOnUse"
                  markerWidth="14"
                  markerHeight="14"
                  refX="12"
                  refY="7"
                  orient="auto"
                >
                  <path d="M 0 0 L 14 7 L 0 14 L 3 7 Z" fill="currentColor" />
                </marker>
              ))}
            </defs>
            {[1, 0.68, 0.36].map((r) => (
              <ellipse
                key={r}
                cx="500"
                cy="350"
                rx={270 * r}
                ry={301 * r}
                className="layer-ring"
              />
            ))}
            {[...links].reverse().map((l) => {
              const a = points.get(l.from)!;
              const b = points.get(l.to)!;
              const group = flow(l, active);
              const x = a.x * 10,
                y = a.y * 7,
                tx = b.x * 10,
                ty = b.y * 7;
              const cx = (x + tx) * 0.31 + 190 - (ty - y) * 0.06,
                cy = (y + ty) * 0.31 + 133 + (tx - x) * 0.06;
              const d = Math.hypot(tx - cx, ty - cy) || 1;
              const dim = focus ? focus !== l : !group;
              return (
                <path
                  key={l.id}
                  className={"layer-" + (group ?? "all")}
                  d={`M${x} ${y} Q${cx} ${cy} ${tx - (18 * (tx - cx)) / d} ${ty - (18 * (ty - cy)) / d}`}
                  fill="none"
                  stroke="currentColor"
                  strokeWidth={1.8 + 11 * Math.sqrt(l.references / largest)}
                  opacity={
                    dim
                      ? 0.095
                      : focus || active.size
                        ? 0.98
                        : 0.22 + 0.76 * Math.sqrt(l.references / largest)
                  }
                  markerEnd={`url(#${uid + (group ?? "all")})`}
                />
              );
            })}
          </svg>
          {nodes.map((node) => {
            const point = points.get(node.name)!;
            const on = active.has(node.name);
            return (
              <button
                type="button"
                key={node.name}
                className="layer-node"
                aria-label={node.name}
                aria-pressed={on}
                data-left={point.left}
                data-muted={
                  !on &&
                  (focus
                    ? focus.from !== node.name && focus.to !== node.name
                    : active.size > 0 && !related.has(node.name))
                }
                style={{ left: point.x + "%", top: point.y + "%" }}
                title={node.description ?? node.name}
                onClick={() => {
                  setHover(undefined);
                  select(
                    on
                      ? selected.filter((n) => n !== node.name)
                      : [...selected, node.name],
                  );
                }}
              >
                <i>{on ? "✓" : ""}</i>
                <span>
                  <strong>{node.name}</strong>
                  {node.files !== undefined && (
                    <small>
                      {t(
                        `파일 ${fmt(node.files)}개`,
                        `${fmt(node.files)} files`,
                      )}
                    </small>
                  )}
                </span>
              </button>
            );
          })}
        </div>
        <div className="layer-caption">
          {active.size ? (
            <>
              {(["incoming", "outgoing", "inside"] as const).map((key, i) => (
                <span key={key} className={"layer-" + key}>
                  ●{" "}
                  {
                    [
                      t("들어옴", "Incoming"),
                      t("나감", "Outgoing"),
                      t("내부", "Inside"),
                    ][i]
                  }
                </span>
              ))}
            </>
          ) : (
            t(
              "레이어를 여러 개 선택해 한 영역으로 볼 수 있습니다.",
              "Select layers to see their shared boundary.",
            )
          )}
        </div>
      </div>
      <aside>
        <div className="layer-totals" aria-live="polite">
          <span>
            {pending
              ? copy.loadingScope
              : active.size
                ? t("경계를 넘는 참조", "Crossing the boundary")
                : groups.all}
          </span>
          <strong>{fmt(total(crossing))}</strong>
          <span>
            {active.size
              ? t(
                  `내부 ${fmt(total(visible) - total(crossing))}곳 · 선택 ${active.size}개`,
                  `${fmt(total(visible) - total(crossing))} inside · ${active.size} selected`,
                )
              : t(
                  "선이 굵을수록 참조하는 곳이 많습니다.",
                  "Thicker lines mean more reference sites.",
                )}
          </span>
        </div>
        <div className="layer-evidence" key={JSON.stringify(selected)}>
          {problem && <ProblemNotice problem={problem} contextInDetails />}
          {members.map((n) => (
            <div className="layer-detail" key={n.name}>
              <button
                type="button"
                disabled={pending}
                onClick={() => open({ kind: "card", id: n.id })}
              >
                {n.name} ↗
              </button>
              {n.description && <p>{n.description}</p>}
            </div>
          ))}
          {(Object.keys(groups) as Flow[]).map((group) => {
            const rows = visible.filter((l) => flow(l, active) === group);
            if (!rows.length) return null;
            return (
              <section
                key={group}
                data-flow={group}
                className={"layer-" + group}
              >
                <h3>
                  {groups[group]}
                  <span>{fmt(total(rows))}</span>
                </h3>
                {rows.map((l) => (
                  <button
                    type="button"
                    key={l.id}
                    disabled={pending}
                    onMouseEnter={() => setHover(l.id)}
                    onMouseLeave={() => setHover(undefined)}
                    onFocus={() => setHover(l.id)}
                    onBlur={() => setHover(undefined)}
                    onClick={() => open({ kind: "edge", id: l.id })}
                  >
                    <span>
                      {l.from} <b>→</b> {l.to}
                    </span>
                    <strong>{fmt(l.references)}</strong>
                  </button>
                ))}
              </section>
            );
          })}
          {!pending && !visible.length && (
            <p>
              {t(
                "레이어 사이에 기록된 참조가 없습니다.",
                "No references recorded between these layers.",
              )}
            </p>
          )}
        </div>
      </aside>
    </section>
  );
}
