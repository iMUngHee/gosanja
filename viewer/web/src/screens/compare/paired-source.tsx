import { useCallback, useRef, useState } from "react";
import type { Location, Route } from "../../../bindings/gosanja_web.js";
import type { Send } from "../../data/browser-worker.ts";
import type { Side } from "../../data/compare/commit-evidence.ts";
import type { CompareSend } from "../../data/compare/request.ts";
import { useCompareText } from "../../i18n/compare-messages.ts";
import { useMapCopy } from "../../i18n/map-copy.ts";
import { SourcePane, type CachedSource } from "../../panels/source.tsx";

export type SourceTarget = {
  path: string;
  focus?: Location;
  definitionKey?: string;
};

export function useReaderSide() {
  const cache = useRef<CachedSource>(undefined);
  const folder = useRef<ReadonlyMap<string, File>>(undefined);
  const wrap = useRef(false);
  const [revision, setRevision] = useState(0);
  const onAttachment = useCallback((source?: CachedSource) => {
    cache.current = source;
    setRevision((prior) => prior + 1);
  }, []);
  const onFolder = useCallback(() => setRevision((prior) => prior + 1), []);
  return { cache, folder, wrap, revision, onAttachment, onFolder };
}

export type ReaderSide = ReturnType<typeof useReaderSide>;

export function snapshotSend(send: CompareSend, side: Side): Send {
  return async (request) => {
    switch (request.kind) {
      case "query":
      case "map":
      case "attach":
      case "open-source":
      case "source":
      case "markers":
      case "source-lines":
      case "syntax":
      case "detach": {
        const reply = await send({ kind: "compareSnapshot", side, request });
        if (reply.kind !== "compareSnapshotResult")
          throw new Error("Unexpected comparison side response");
        return reply.reply;
      }
      default:
        throw new Error("Open the comparison side as a separate snapshot");
    }
  };
}

export function PairedSource({
  title,
  target,
  reader,
  hasOriginals,
  send,
  hideTests,
  onEntity,
  unavailable,
  openInMap,
  wide,
  toggleWidth,
}: {
  title: string;
  target?: SourceTarget;
  reader: ReaderSide;
  hasOriginals: boolean;
  send: Send;
  hideTests: boolean;
  onEntity: (route: Route, focus?: Location) => void;
  unavailable?: boolean;
  openInMap?: () => void;
  wide: boolean;
  toggleWidth: () => void;
}) {
  const { labels } = useCompareText();
  const copy = useMapCopy();
  return (
    <section className="paired-source-side" aria-label={title}>
      <header className="paired-source-title">
        <h3>{title}</h3>
        {openInMap && (
          <button type="button" onClick={openInMap}>
            {target?.definitionKey
              ? copy.enterDefinition
              : labels.paired.openInMap}
          </button>
        )}
      </header>
      {target ? (
        <SourcePane
          key={target.path}
          path={target.path}
          focus={target.focus}
          send={send}
          onEntity={onEntity}
          cachedSource={reader.cache}
          sourceFolder={reader.folder}
          hasOriginals={hasOriginals}
          wrapSource={reader.wrap}
          hideTests={hideTests}
          onAttachment={reader.onAttachment}
          onFolder={reader.onFolder}
          mapReader={{ wide, toggleWidth }}
        />
      ) : (
        <p>
          {unavailable
            ? labels.paired.sourceUnknown
            : labels.paired.sourceAbsent}
        </p>
      )}
    </section>
  );
}
