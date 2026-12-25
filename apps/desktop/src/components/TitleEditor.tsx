import { useEffect, useState } from "react";
import { Pencil } from "lucide-react";
import type { Session } from "../lib/types";
import { cn } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";

export function TitleEditor({
  session,
  dense = false,
}: {
  session: Session | null;
  dense?: boolean;
}) {
  const renameSession = useAppStore((state) => state.renameSession);
  const [editing, setEditing] = useState(false);
  const [value, setValue] = useState("");

  useEffect(() => {
    setEditing(false);
    setValue(session?.title ?? "");
  }, [session?.id, session?.title]);

  if (!session) {
    return (
      <span
        className={cn(
          "truncate font-semibold text-ink",
          dense ? "text-[13px]" : "text-[14px]",
        )}
      >
        新任务
      </span>
    );
  }

  const commit = () => {
    if (!editing) return;
    setEditing(false);
    const next = value.trim();
    if (next && next !== session.title) {
      void renameSession(session.id, next);
    } else {
      setValue(session.title);
    }
  };

  if (editing) {
    return (
      <input
        autoFocus
        value={value}
        maxLength={80}
        aria-label="任务标题"
        onChange={(event) => setValue(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === "Enter") {
            event.preventDefault();
            event.currentTarget.blur();
          } else if (event.key === "Escape") {
            setValue(session.title);
            setEditing(false);
          }
        }}
        className={cn(
          "w-full rounded-lg border border-brand/35 bg-surface font-semibold text-ink outline-none ring-4 ring-brand/8",
          dense
            ? "max-w-[320px] px-2 py-0.5 text-[13px]"
            : "max-w-[380px] px-2 py-1 text-[14px]",
        )}
      />
    );
  }

  return (
    <button
      type="button"
      title="点击重命名"
      onClick={() => {
        setValue(session.title);
        setEditing(true);
      }}
      className={cn(
        "group flex min-w-0 items-center gap-1.5 rounded-lg px-1.5 text-left transition",
        dense ? "py-1 hover:bg-rail-strong" : "-ml-1.5 py-1 hover:bg-surface",
      )}
    >
      <span
        className={cn(
          "truncate font-semibold text-ink",
          dense ? "text-[13px]" : "text-[14px]",
        )}
      >
        {session.title || "新对话"}
      </span>
      <Pencil
        className="size-3 shrink-0 text-faint opacity-0 transition group-hover:opacity-100"
        strokeWidth={1.8}
      />
    </button>
  );
}
