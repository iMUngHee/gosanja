import { useEffect, useState, useSyncExternalStore } from "react";
import type { Location } from "../../bindings/gosanja_web.js";
import { discussionCopy } from "../i18n/discussion.ts";
import type { Locale } from "../i18n/locale.ts";
import { discussionFrom, type Step } from "./discussion.ts";
import "./discussion.css";

function watchHash(update: () => void) {
  window.addEventListener("hashchange", update);
  return () => window.removeEventListener("hashchange", update);
}
function currentHash() {
  return location.hash;
}

export function DiscussionBar({
  visible,
  locale,
  identity,
  example,
  focus,
  open,
}: {
  visible: boolean;
  locale: Locale;
  identity?: string;
  example: boolean;
  focus?: Location;
  open: (step: Step) => void;
}) {
  const [collapsed, setCollapsed] = useState(false);
  const hash = useSyncExternalStore(watchHash, currentHash);
  const copy = discussionCopy[locale];
  const board =
    discussionFrom(hash, identity) ??
    (example
      ? {
          question: copy.question,
          steps: [
            {
              title: copy.render,
              note: copy.renderNote,
              file: "src/views.rs",
              line: 4,
            },
            {
              title: copy.empty,
              note: copy.emptyNote,
              file: "src/views.rs",
              line: 12,
            },
            {
              title: copy.api,
              note: copy.apiNote,
              file: "src/lib.rs",
              line: 5,
            },
          ],
        }
      : undefined);
  const [last, setLast] = useState(0);
  const current =
    typeof board === "object"
      ? board.steps.findIndex(
          (step) => step.file === focus?.file && step.line === focus.line + 1,
        )
      : -1;
  useEffect(() => {
    if (current >= 0) setLast(current);
  }, [current]);
  if (!visible || !board) return null;
  if (typeof board === "string")
    return (
      <div className="discussion" role="status">
        {copy[board]}
      </div>
    );
  const active = board.steps[current >= 0 ? current : last] ?? board.steps[0];
  return (
    <section className="discussion" aria-label={copy.label}>
      <header>
        <h2>{board.question}</h2>
        <button
          type="button"
          aria-expanded={!collapsed}
          onClick={() => setCollapsed(!collapsed)}
        >
          {collapsed ? copy.expand : copy.collapse}
        </button>
      </header>
      {!collapsed && (
        <>
          <ol>
            {board.steps.map((step, index) => (
              <li key={index}>
                <button
                  type="button"
                  onClick={() => open(step)}
                  aria-current={index === current ? "step" : undefined}
                >
                  <span>{index + 1}</span>
                  {step.title}
                </button>
              </li>
            ))}
          </ol>
          <div className="discussion-note" aria-live="polite">
            <p>
              {hash.startsWith("#discussion=") && (
                <strong>{copy.author} · </strong>
              )}
              {active.note}
            </p>
            <button type="button" onClick={() => open(active)}>
              <code>
                {active.file}:{active.line}
              </code>
            </button>
          </div>
        </>
      )}
    </section>
  );
}
