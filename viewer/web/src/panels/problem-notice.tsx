import { useDisplay } from "../i18n/display-text.js";
import type { Problem } from "../data/input.js";
import { Notice } from "../ui/notice.js";

export function ProblemNotice({ problem }: { problem: Problem }) {
  const { messages, text, formatNumber, limitName } = useDisplay();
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

  return (
    <Notice
      file={
        problem.file
          ? problem.file +
            (problem.line === undefined ? "" : messages.errorLine(problem.line))
          : undefined
      }
      description={description}
      limit={
        limit &&
        messages.limit(
          limitName(limit.name),
          formatNumber(BigInt(limit.maximum)),
          formatNumber(BigInt(limit.observed)),
          formatNumber(BigInt(limit.excess)),
          limit.at_least,
        )
      }
      diagnosticText={diagnosticText}
      labels={messages}
    />
  );
}
