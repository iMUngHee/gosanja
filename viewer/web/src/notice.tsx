import type { Problem } from "../bindings/gosanja_web.js";
import { messages } from "./messages.js";

export function ProblemNotice({ problem }: { problem: Problem }) {
  const limit = problem.limit;
  return (
    <div class="problem" role="alert">
      <strong>
        {problem.file}
        {problem.line === undefined ? "" : messages.errorLine(problem.line)}
      </strong>
      <span>{problem.message}</span>
      {limit && (
        <span>
          {messages.limit(
            limit.name,
            limit.maximum,
            limit.observed,
            limit.excess,
            limit.at_least,
          )}
        </span>
      )}
    </div>
  );
}
