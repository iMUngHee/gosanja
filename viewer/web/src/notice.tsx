import { useState } from "preact/hooks";
import { useDisplay } from "./display-text.js";
import type { Problem } from "./input.js";

export function ProblemNotice({ problem }: { problem: Problem }) {
  const { messages, text, formatNumber, limitName } = useDisplay();
  const [copy, setCopy] = useState<{ diagnostic: string; success: boolean }>();
  const { message, limit, diagnostic } = problem;
  const context = problem.file
    ? problem.line === undefined
      ? problem.file
      : `${problem.file}:${problem.line}`
    : undefined;
  const diagnosticText =
    diagnostic && context ? `${context}: ${diagnostic}` : diagnostic;
  const description =
    "id" in message
      ? text(message)
      : message.label === "hostStatus"
        ? messages.hostStatus(message.status)
        : message.label === "sourceMissingFromFolder"
          ? messages.sourceMissingFromFolder(message.count, message.path)
          : messages[message.label];

  async function copyDiagnostic(value: string) {
    try {
      await navigator.clipboard.writeText(value);
      setCopy({ diagnostic: value, success: true });
    } catch {
      setCopy({ diagnostic: value, success: false });
    }
  }

  return (
    <div class="problem" role="alert">
      {problem.file && (
        <strong>
          {problem.file}
          {problem.line === undefined ? "" : messages.errorLine(problem.line)}
        </strong>
      )}
      <span>{description}</span>
      {limit && (
        <span>
          {messages.limit(
            limitName(limit.name),
            formatNumber(BigInt(limit.maximum)),
            formatNumber(BigInt(limit.observed)),
            formatNumber(BigInt(limit.excess)),
            limit.at_least,
          )}
        </span>
      )}
      {diagnosticText && (
        <details class="technical-diagnostic">
          <summary>{messages.technicalDiagnostic}</summary>
          <pre>
            <code>{diagnosticText}</code>
          </pre>
          {navigator.clipboard && (
            <button
              class="text-button"
              onClick={() => void copyDiagnostic(diagnosticText)}
            >
              {messages.copyDiagnostic}
            </button>
          )}
          {copy?.diagnostic === diagnosticText && (
            <span role="status">
              {copy.success
                ? messages.diagnosticCopied
                : messages.diagnosticCopyFailed}
            </span>
          )}
        </details>
      )}
    </div>
  );
}
