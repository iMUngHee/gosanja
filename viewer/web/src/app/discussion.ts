export type Step = { title: string; note: string; file: string; line: number };
export type Discussion = { question: string; steps: Step[] };

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}
function label(value: unknown, limit: number): value is string {
  return (
    typeof value === "string" &&
    value.trim().length > 0 &&
    value.length <= limit
  );
}
function step(value: unknown): value is Step {
  return (
    object(value) &&
    label(value.title, 80) &&
    label(value.note, 600) &&
    label(value.file, 1024) &&
    !value.file.includes("\\") &&
    value.file
      .split("/")
      .every((part) => part && part !== "." && part !== "..") &&
    typeof value.line === "number" &&
    Number.isSafeInteger(value.line) &&
    value.line >= 1 &&
    value.line <= 0xffffffff
  );
}

// A shared note belongs to the exact graph it was written against. It can point
// into that graph but never supplies a snapshot URL, HTML or a worker command.
export function discussionFrom(
  hash: string,
  identity?: string,
): Discussion | "invalid" | "stale" | undefined {
  if (!hash.startsWith("#discussion=")) return;
  if (hash.length > 65536) return "invalid";
  try {
    const value: unknown = JSON.parse(
      decodeURIComponent(hash.slice("#discussion=".length)),
    );
    if (
      !object(value) ||
      !label(value.question, 240) ||
      !Array.isArray(value.steps) ||
      value.steps.length === 0 ||
      value.steps.length > 12 ||
      !value.steps.every(step) ||
      typeof value.snapshot !== "string" ||
      !/^[a-f0-9]{64}$/.test(value.snapshot)
    )
      return "invalid";
    if (value.snapshot !== identity) return "stale";
    return {
      question: value.question,
      steps: value.steps.map(({ title, note, file, line }) => ({
        title,
        note,
        file,
        line,
      })),
    };
  } catch {
    return "invalid";
  }
}
