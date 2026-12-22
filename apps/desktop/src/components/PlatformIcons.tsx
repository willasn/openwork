import { useId } from "react";

export type DesktopOs = "macos" | "windows" | "linux";

export function detectOs(): DesktopOs {
  const ua = navigator.userAgent.toLowerCase();
  if (ua.includes("mac")) return "macos";
  if (ua.includes("win")) return "windows";
  return "linux";
}

export function FinderIcon({ className }: { className?: string }) {
  const id = useId();
  return (
    <svg viewBox="0 0 32 32" aria-hidden="true" className={className}>
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#49c8ff" />
          <stop offset="1" stopColor="#0e92f4" />
        </linearGradient>
      </defs>
      <rect x="1" y="1" width="30" height="30" rx="7.5" fill={`url(#${id})`} />
      <path
        d="M16.5 4.5h5.5a5.5 5.5 0 0 1 5.5 5.5v12a5.5 5.5 0 0 1-5.5 5.5h-5.5V4.5Z"
        fill="#e2f5ff"
      />
      <rect x="11.3" y="11" width="2.4" height="4.4" rx="1.2" fill="#0a3a66" />
      <rect x="18.3" y="11" width="2.4" height="4.4" rx="1.2" fill="#0a3a66" />
      <path
        d="M9.8 18.6c1.7 3.4 4.4 5.1 6.6 5.1s4.9-1.7 6.6-5.1"
        fill="none"
        stroke="#0a3a66"
        strokeWidth="2"
        strokeLinecap="round"
      />
    </svg>
  );
}

export function ExplorerIcon({ className }: { className?: string }) {
  const id = useId();
  return (
    <svg viewBox="0 0 32 32" aria-hidden="true" className={className}>
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#ffd659" />
          <stop offset="1" stopColor="#f4b21c" />
        </linearGradient>
      </defs>
      <rect x="1" y="1" width="30" height="30" rx="7.5" fill="#e9f4ff" />
      <path
        d="M6.5 10.5h6.2l2.3 2.8h10.5a1.8 1.8 0 0 1 1.8 1.8v6.6a1.8 1.8 0 0 1-1.8 1.8H6.5a1.8 1.8 0 0 1-1.8-1.8v-9.4a1.8 1.8 0 0 1 1.8-1.8Z"
        fill={`url(#${id})`}
      />
      <rect x="8" y="12.3" width="16" height="2" rx="1" fill="#fff4c2" />
    </svg>
  );
}

export function FileManagerIcon({
  os,
  className,
}: {
  os: DesktopOs;
  className?: string;
}) {
  if (os === "macos") return <FinderIcon className={className} />;
  if (os === "windows") return <ExplorerIcon className={className} />;
  const id = useId();
  return (
    <svg viewBox="0 0 32 32" aria-hidden="true" className={className}>
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="#7fb2f7" />
          <stop offset="1" stopColor="#3e7de0" />
        </linearGradient>
      </defs>
      <rect x="1" y="1" width="30" height="30" rx="7.5" fill={`url(#${id})`} />
      <path
        d="M7 11h6l2 2.4h10a1.6 1.6 0 0 1 1.6 1.6v5.6a1.6 1.6 0 0 1-1.6 1.6H7a1.6 1.6 0 0 1-1.6-1.6V12.6A1.6 1.6 0 0 1 7 11Z"
        fill="#eaf3ff"
      />
    </svg>
  );
}
