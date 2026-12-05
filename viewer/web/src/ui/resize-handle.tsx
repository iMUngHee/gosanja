import { useRef } from "react";

export function ResizeHandle({
  label,
  side,
  size,
  minimum,
  maximum,
  resize,
}: {
  label: string;
  side: "left" | "right";
  size: number;
  minimum: number;
  maximum: number;
  resize: (value: number) => void;
}) {
  const drag = useRef<{ x: number; size: number } | null>(null);
  const direction = side === "left" ? 1 : -1;
  const apply = (value: number) =>
    resize(Math.max(minimum, Math.min(maximum, value)));
  return (
    <div
      className="shell-panel-grip"
      data-side={side}
      role="separator"
      aria-label={label}
      aria-orientation="vertical"
      aria-valuemin={minimum}
      aria-valuemax={maximum}
      aria-valuenow={size}
      tabIndex={0}
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = { x: event.clientX, size };
      }}
      onPointerMove={(event) => {
        if (drag.current)
          apply(
            drag.current.size + (event.clientX - drag.current.x) * direction,
          );
      }}
      onLostPointerCapture={() => {
        drag.current = null;
      }}
      onKeyDown={(event) => {
        const { key } = event;
        if (key === "ArrowLeft" || key === "ArrowRight") {
          event.preventDefault();
          apply(size + (key === "ArrowLeft" ? -12 : 12) * direction);
        } else if (key === "Home" || key === "End") {
          event.preventDefault();
          apply(key === "Home" ? minimum : maximum);
        }
      }}
    />
  );
}
