import type { CSSProperties, ReactNode } from "react";
import "./map-workspace.css";

export function MapWorkspace({
  className,
  drawer,
  sourceOpen,
  dismissSelection,
  dismissDrawer,
  dismissSource,
  children,
  style,
}: {
  className: string;
  drawer?: string;
  sourceOpen?: boolean;
  dismissSelection?: () => boolean;
  dismissDrawer: () => void;
  dismissSource: () => void;
  children: ReactNode;
  style?: CSSProperties;
}) {
  return (
    <div
      className={className}
      style={style}
      onKeyDown={(event) => {
        if (event.key !== "Escape" || event.defaultPrevented) return;
        const target = event.target as HTMLElement;
        if (
          !target.closest("input, textarea, select, [contenteditable=true]") &&
          dismissSelection?.()
        ) {
          event.preventDefault();
          return;
        }
        if (!drawer && !sourceOpen) return;
        const panel =
          target.closest<HTMLElement>("[data-map-drawer]")?.dataset.mapDrawer;
        const closing = panel ?? (sourceOpen ? "source" : drawer);
        if (!closing) return;
        event.preventDefault();
        if (closing === "source") dismissSource();
        else dismissDrawer();
        event.currentTarget
          .querySelector<HTMLButtonElement>(
            '[data-map-toggle="' + CSS.escape(closing) + '"]',
          )
          ?.focus();
      }}
    >
      {children}
    </div>
  );
}
