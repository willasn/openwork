import { useState } from "react";
import { ChevronDown, ChevronRight, CircleCheck, CircleDashed, Loader2 } from "lucide-react";
import type { Todo } from "../lib/types";

export function TodoList({ todos }: { todos: Todo[] }) {
  const [open, setOpen] = useState(true);
  if (todos.length === 0) return null;
  const done = todos.filter((todo) => todo.status === "completed").length;
  return (
    <div className="mx-auto w-full max-w-[800px] shrink-0 px-7 pb-2">
      <div className="rounded-xl border border-line bg-panel/50">
        <button
          type="button"
          onClick={() => setOpen((value) => !value)}
          className="flex w-full items-center gap-1.5 px-3.5 py-2 text-left text-[12px] text-ink-soft transition hover:text-ink"
        >
          {open ? (
            <ChevronDown className="size-3.5 text-faint" strokeWidth={2} />
          ) : (
            <ChevronRight className="size-3.5 text-faint" strokeWidth={2} />
          )}
          <span className="font-medium">任务计划</span>
          <span className="text-[11px] tabular-nums text-faint">
            {done}/{todos.length}
          </span>
        </button>
        {open && (
          <ul className="space-y-1 border-t border-line/60 px-3.5 py-2">
            {todos.map((todo) => (
              <li key={todo.id} className="flex items-start gap-2 text-[12px] leading-5">
                {todo.status === "completed" ? (
                  <CircleCheck className="mt-0.5 size-3.5 shrink-0 text-brand" strokeWidth={2} />
                ) : todo.status === "in_progress" ? (
                  <Loader2 className="mt-0.5 size-3.5 shrink-0 animate-spin text-amber" strokeWidth={2} />
                ) : (
                  <CircleDashed className="mt-0.5 size-3.5 shrink-0 text-faint" strokeWidth={1.8} />
                )}
                <span
                  className={
                    todo.status === "completed"
                      ? "text-faint line-through"
                      : todo.status === "in_progress"
                        ? "text-ink"
                        : "text-ink-soft"
                  }
                >
                  {todo.content}
                </span>
              </li>
            ))}
          </ul>
        )}
      </div>
    </div>
  );
}
