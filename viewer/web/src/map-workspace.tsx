import type { ComponentChildren } from "preact";
import "./map-workspace.css";

export function MapWorkspace({
  className,
  drawer,
  sourceOpen,
  dismissDrawer,
  dismissSource,
  children,
}: {
  className: string;
  drawer?: string;
  sourceOpen?: boolean;
  dismissDrawer: () => void;
  dismissSource: () => void;
  children: ComponentChildren;
}) {
  return (
    <div
      class={className}
      onKeyDown={(event) => {
        if (
          (!drawer && !sourceOpen) ||
          event.key !== "Escape" ||
          event.defaultPrevented
        )
          return;
        const panel = (event.target as HTMLElement).closest<HTMLElement>(
          "[data-map-drawer]",
        )?.dataset.mapDrawer;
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
