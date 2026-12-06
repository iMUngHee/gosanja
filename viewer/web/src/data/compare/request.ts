import type {
  CompareRequest,
  CompareRoute,
  CompareView,
} from "../../../bindings/gosanja_web.js";
import { BrowserWorker, type CompareProgress } from "../browser-worker.ts";
import type { CompareCommand, CompareReply } from "./worker.ts";

export type CompareSend = (
  command: CompareCommand,
) => Promise<
  Exclude<CompareReply, { kind: "compareProgress" | "compareError" }>
>;

export function createCompareWorker(
  progress: (reply: CompareProgress) => void,
) {
  return new BrowserWorker(
    new Worker(new URL("../worker.ts", import.meta.url), { type: "module" }),
    () => {},
    progress,
  );
}

export type CompareFilter = NonNullable<CompareRequest["filter"]>;
type Paged = Extract<CompareView, { page: unknown }>;
type Pages = { [View in Paged as View["kind"]]: View["page"] };
type PageKind = keyof Pages;

export async function comparePage<K extends PageKind>(
  send: CompareSend,
  route: Extract<CompareRoute, { kind: PageKind }> & { kind: K },
  filter?: CompareFilter,
  offset?: number,
  limit = 64,
): Promise<Pages[K]> {
  const reply = await send({
    kind: "compareQuery",
    query: { route, filter, offset, limit },
  });
  if (reply.kind !== "compareResult" || reply.view.kind !== route.kind)
    throw new Error("Unexpected comparison page");
  // The reply discriminant above ties the page type to the requested route.
  return reply.view.page as Pages[K];
}

export async function comparePages<K extends "modules" | "edges">(
  send: CompareSend,
  route: Extract<CompareRoute, { kind: "modules" | "edges" }> & { kind: K },
  filter: CompareFilter,
  signal: AbortSignal,
) {
  const items: Pages[K]["items"][number][] = [];
  let offset: number | undefined = 0;
  do {
    signal.throwIfAborted();
    const page: Pages[K] = await comparePage<K>(
      send,
      route,
      filter,
      offset,
      200,
    );
    items.push(...page.items);
    offset = page.next_offset;
  } while (offset !== undefined);
  return items;
}
