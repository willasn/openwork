import { cn } from "../lib/utils";
import logoUrl from "../assets/logo-q.png";

export function LogoMark({
  size = 32,
  className,
}: {
  size?: number;
  className?: string;
}) {
  return (
    <img
      src={logoUrl}
      width={size}
      height={size}
      alt=""
      aria-hidden="true"
      draggable={false}
      className={cn("drag-none shrink-0 select-none", className)}
    />
  );
}
