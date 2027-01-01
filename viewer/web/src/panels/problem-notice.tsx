import { useDisplay } from "../i18n/display-text.js";
import type { Problem } from "../data/input.js";
import { Notice } from "../ui/notice.js";

export function useProblemDescription(problem?: Problem) {
  const { messages, text } = useDisplay();
  const message = problem?.message;
  if (!message) return;
  return "id" in message
    ? text(message)
    : message.label === "hostStatus"
      ? messages.hostStatus(message.status)
      : message.label === "sourceMissingFromFolder"
        ? messages.sourceMissingFromFolder(message.count, message.path)
        : messages[message.label];
}

export function ProblemNotice({
  problem,
  contextInDetails,
  description,
}: {
  problem: Problem;
  contextInDetails?: boolean;
  description?: string;
}) {
  const { messages, formatNumber, limitName } = useDisplay();
  const { limit, diagnostic } = problem;
  const context = problem.file
    ? problem.line === undefined
      ? problem.file
      : `${problem.file}:${problem.line}`
    : undefined;
  const file = problem.file
    ? problem.file +
      (problem.line === undefined ? "" : messages.errorLine(problem.line))
    : undefined;
  const diagnosticText =
    diagnostic && context
      ? `${context}: ${diagnostic}`
      : (diagnostic ?? (contextInDetails ? context : undefined));
  const reason = useProblemDescription(problem) ?? messages.requestFailed;

  return (
    <Notice
      file={contextInDetails ? undefined : file}
      detailFile={contextInDetails && diagnostic ? file : undefined}
      description={description ?? reason}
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
