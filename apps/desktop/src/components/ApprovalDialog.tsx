import { useEffect, useState } from "react";
import {
  Folder,
  Loader2,
  MessageSquareText,
  Play,
  Plug,
  ShieldAlert,
  Terminal,
  X,
} from "lucide-react";
import { useAppStore } from "../store/useAppStore";
import { Modal } from "./Modal";

function prettyJson(raw: string | null | undefined): string {
  if (!raw) return "{}";
  try {
    return JSON.stringify(JSON.parse(raw), null, 2);
  } catch {
    return raw;
  }
}

export function ApprovalDialog() {
  const approvals = useAppStore((state) => state.approvals);
  const sessions = useAppStore((state) => state.sessions);
  const respondApproval = useAppStore((state) => state.respondApproval);
  const approval = approvals.length > 0 ? approvals[0] : null;
  const [busy, setBusy] = useState<"allow" | "deny" | null>(null);

  useEffect(() => {
    setBusy(null);
  }, [approval?.approvalId]);

  if (!approval) return null;

  const isMcp = approval.kind === "mcp";
  const sessionTitle =
    sessions.find((session) => session.id === approval.sessionId)?.title ?? "";

  const decide = async (allow: boolean) => {
    setBusy(allow ? "allow" : "deny");
    try {
      await respondApproval(approval.approvalId, allow);
    } finally {
      setBusy(null);
    }
  };

  return (
    <Modal dismissable={false} className="max-w-[560px]">
      <div
        role="document"
        className="overflow-hidden rounded-2xl border border-line bg-surface shadow-[0_32px_90px_-32px_rgba(20,18,14,0.65)]"
      >
        <div className="flex items-start gap-3.5 px-6 pb-5 pt-6">
          <div className="relative flex size-11 shrink-0 items-center justify-center rounded-2xl bg-amber-soft text-amber">
            {isMcp ? (
              <Plug className="size-5" strokeWidth={1.9} />
            ) : (
              <Terminal className="size-5" strokeWidth={1.9} />
            )}
            <span className="absolute -right-0.5 -top-0.5 size-2.5 rounded-full bg-amber ring-2 ring-white" />
          </div>
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="text-[16px] font-semibold tracking-[-0.01em] text-ink">
                {isMcp ? "需要你确认这次工具调用" : "需要你确认这条命令"}
              </h2>
              <span className="rounded-full bg-amber-soft px-2 py-0.5 text-[10.5px] font-medium text-amber">
                {isMcp ? "外部 MCP" : "终端执行"}
              </span>
            </div>
            <p className="mt-1.5 text-[12.5px] leading-[1.7] text-muted">
              {isMcp ? (
                <>
                  Agent 想通过 MCP 服务「{approval.mcpServer ?? approval.cwd}」调用工具
                  <span className="font-medium text-ink-soft"> {approval.mcpTool ?? approval.command}</span>
                  {sessionTitle ? `（任务「${sessionTitle}」）` : ""}，确认后才会执行。
                </>
              ) : (
                <>
                  Agent 想在当前工作区运行下面的命令
                  {sessionTitle ? `（任务「${sessionTitle}」）` : ""}，确认后才会执行。
                </>
              )}
            </p>
          </div>
        </div>

        <div className="space-y-3 px-6">
          {isMcp ? (
            <div>
              <div className="mb-1.5 text-[11px] font-semibold uppercase tracking-[0.1em] text-faint">
                调用参数
              </div>
              <pre className="scroll-thin max-h-52 overflow-auto whitespace-pre-wrap break-all rounded-xl border border-[#2c3a35] bg-[#18231f] px-4 py-3.5 font-mono text-[12px] leading-[1.65] text-[#e8f0ec]">
                {prettyJson(approval.mcpArguments)}
              </pre>
            </div>
          ) : (
            <div>
              <div className="mb-1.5 text-[11px] font-semibold uppercase tracking-[0.1em] text-faint">
                命令
              </div>
              <pre className="scroll-thin max-h-52 overflow-auto whitespace-pre-wrap break-all rounded-xl border border-[#2c3a35] bg-[#18231f] px-4 py-3.5 font-mono text-[12.5px] leading-[1.7] text-[#e8f0ec]">
                <span className="mr-2 select-none text-[#7fae9d]">$</span>
                {approval.command}
              </pre>
            </div>
          )}

          {approval.reason && (
            <div className="flex items-start gap-2 rounded-xl bg-panel px-3.5 py-2.5 text-[12.5px] leading-[1.65] text-ink-soft">
              <MessageSquareText className="mt-0.5 size-3.5 shrink-0 text-muted" strokeWidth={1.9} />
              <span>
                <span className="font-medium text-ink">执行目的：</span>
                {approval.reason}
              </span>
            </div>
          )}

          <div className="flex items-start gap-2.5 rounded-xl border border-line bg-panel/60 px-3.5 py-2.5">
            {isMcp ? (
              <Plug className="mt-0.5 size-3.5 shrink-0 text-muted" strokeWidth={1.9} />
            ) : (
              <Folder className="mt-0.5 size-3.5 shrink-0 text-muted" strokeWidth={1.9} />
            )}
            <div className="min-w-0">
              <div className="text-[10.5px] font-medium text-faint">
                {isMcp ? "MCP 服务" : "工作目录"}
              </div>
              <div className="mt-0.5 break-all font-mono text-[11px] leading-[1.55] text-ink-soft">
                {isMcp ? (approval.mcpServer ?? approval.cwd) : approval.cwd}
              </div>
            </div>
          </div>

          <div className="flex items-start gap-2 rounded-xl bg-amber-soft/60 px-3.5 py-2.5 text-[11.5px] leading-[1.65] text-[#7a5219]">
            <ShieldAlert className="mt-0.5 size-3.5 shrink-0 text-amber" strokeWidth={2} />
            <span>
              {isMcp
                ? "工具由外部 MCP 服务提供，可能读写文件或访问网络，请确认内容安全后再允许。拒绝后 Agent 会说明情况或换方案。"
                : "命令会以你的用户权限在本机执行，请确认内容安全后再允许。拒绝后 Agent 会换一种方式继续，或向你说明原因。"}
            </span>
          </div>
        </div>

        <div className="mt-5 flex items-center justify-between gap-3 border-t border-line bg-panel/60 px-6 py-4">
          <div className="min-w-0 text-[11px] text-faint">
            {approvals.length > 1 ? `还有 ${approvals.length - 1} 个待确认请求` : "等待你的决定…"}
          </div>
          <div className="flex shrink-0 gap-2">
            <button
              type="button"
              disabled={busy !== null}
              onClick={() => void decide(false)}
              className="inline-flex items-center gap-1.5 rounded-xl border border-line bg-white px-4 py-2 text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas disabled:opacity-60"
            >
              {busy === "deny" ? (
                <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />
              ) : (
                <X className="size-3.5" strokeWidth={2} />
              )}
              拒绝
            </button>
            <button
              type="button"
              disabled={busy !== null}
              onClick={() => void decide(true)}
              className="inline-flex items-center gap-1.5 rounded-xl bg-brand px-4 py-2 text-[12.5px] font-semibold text-white shadow-[0_8px_20px_-10px_rgba(27,92,75,0.85)] transition hover:bg-brand-strong disabled:opacity-60"
            >
              {busy === "allow" ? (
                <Loader2 className="size-3.5 animate-spin" strokeWidth={2.2} />
              ) : (
                <Play className="size-3.5" fill="currentColor" strokeWidth={0} />
              )}
              允许执行
            </button>
          </div>
        </div>
      </div>
    </Modal>
  );
}
