import { cn } from "../lib/utils";

export function LogoMark({
  size = 32,
  className,
}: {
  size?: number;
  className?: string;
}) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 32 32"
      fill="none"
      className={cn("drag-none shrink-0", className)}
      aria-hidden="true"
    >
      <rect width="32" height="32" rx="9" fill="#1b5c4b" />
      <path
        d="M8.5 9.5h10.25a4.25 4.25 0 0 1 4.25 4.25V22.5H12.75A4.25 4.25 0 0 1 8.5 18.25V9.5Z"
        fill="#fbfaf6"
      />
      <path
        d="M12.4 13.2h6.2M12.4 16.4h4.2"
        stroke="#1b5c4b"
        strokeWidth="1.8"
        strokeLinecap="round"
      />
      <circle cx="23.2" cy="9.2" r="2.5" fill="#e7b569" />
    </svg>
  );
}

export function BrandLockup({ compact = false }: { compact?: boolean }) {
  return (
    <div className="flex items-center gap-2.5">
      <LogoMark size={compact ? 28 : 32} />
      <div className="leading-none">
        <div
          className={cn(
            "font-semibold tracking-[-0.02em] text-ink",
            compact ? "text-[14px]" : "text-[15.5px]",
          )}
        >
          OpenWork
        </div>
        {!compact && (
          <div className="mt-1 text-[10.5px] font-medium tracking-[0.14em] text-muted uppercase">
            AI 工作台
          </div>
        )}
      </div>
    </div>
  );
}
