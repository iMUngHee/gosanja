import { useDisplay } from "../i18n/display-text.js";
import type { View } from "../../bindings/gosanja_web.js";
import { ScopeList } from "./details.js";

export function Confidence({
  overview,
  openGaps,
}: {
  overview: View;
  openGaps: () => void;
}) {
  const { messages } = useDisplay();
  return (
    <section className="panel confidence" aria-labelledby="confidence-title">
      <h1 id="confidence-title">{messages.sections.Confidence}</h1>
      <ScopeList overview={overview} />
      <button className="quiet" onClick={openGaps}>
        {messages.openRecordedGaps}
      </button>
    </section>
  );
}
