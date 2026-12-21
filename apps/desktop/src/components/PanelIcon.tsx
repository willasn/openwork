import { cn } from "../lib/utils";

type PanelSide = "left" | "right" | "bottom";

const STRIPS: Record<PanelSide, { x: number; y: number; width: number; height: number }> = {
  left: { x: 6, y: 7, width: 3.4, height: 10 },
  right: { x: 14.6, y: 7, width: 3.4, height: 10 },
  bottom: { x: 6, y: 13.6, width: 12, height: 3.4 },
};

export function PanelIcon({ side, className }: { side: PanelSide; className?: string }) {
  const strip = STRIPS[side];
  return (
    <svg
      viewBox="0 0 24 24"
      fill="none"
      aria-hidden="true"
      className={cn("size-4 shrink-0", className)}
    >
      <rect
        x="3"
        y="4"
        width="18"
        height="16"
        rx="3.2"
        stroke="currentColor"
        strokeWidth="1.8"
      />
      <rect
        x={strip.x}
        y={strip.y}
        width={strip.width}
        height={strip.height}
        rx="1.2"
        fill="currentColor"
        opacity="0.5"
      />
    </svg>
  );
}
