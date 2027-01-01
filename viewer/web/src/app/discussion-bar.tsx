import { useState, useSyncExternalStore } from "react";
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
  locale,
  identity,
  example,
  focus,
  open,
}: {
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
              title: copy.api,
              note: copy.apiNote,
              file: "src/lib.rs",
              line: 5,
            },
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
          ],
        }
      : undefined);
  if (!board) return null;
  if (typeof board === "string")
    return (
      <div className="discussion" role="status">
        {copy[board]}
      </div>
    );
  const current = board.steps.findIndex(
    (step) => step.file === focus?.file && step.line === focus.line + 1,
  );
  const selected = current >= 0 ? current : example && !hash ? 1 : 0;
  const active = board.steps[selected];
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
                  aria-current={index === selected ? "step" : undefined}
                >
                  <span>{index + 1}</span>
                  {step.title}
                </button>
              </li>
            ))}
          </ol>
          <div className="discussion-note" aria-live="polite">
            <p>{active.note}</p>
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
