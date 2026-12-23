import ReactMarkdown from "react-markdown";
import { renderToStaticMarkup } from "react-dom/server";
import remarkGfm from "remark-gfm";
import type { Artifact, Message, Session } from "./types";

export interface SessionExportInput {
  session: Session;
  messages: Message[];
  artifacts: Artifact[];
}

const EXPORT_PLUGINS = [remarkGfm];

function pad(value: number) {
  return value.toString().padStart(2, "0");
}

function formatNow(date = new Date()): string {
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

function escapeHtml(value: string): string {
  return value
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

export function safeFileName(title: string): string {
  const cleaned = title
    .trim()
    .replace(/[\\/:*?"<>|\r\n]+/g, "-")
    .replace(/\s+/g, " ")
    .replace(/^[.\s-]+|[.\s-]+$/g, "");
  return cleaned.slice(0, 60) || "会话";
}

function attachmentName(path: string): string {
  return path.split(/[\\/]/).pop() || "附件";
}

function visibleTurns(
  messages: Message[],
): { role: "user" | "assistant"; content: string; attachments: string[] }[] {
  const turns: { role: "user" | "assistant"; content: string; attachments: string[] }[] = [];
  for (const message of messages) {
    const content = message.content.trim();
    const attachments = (message.attachments ?? []).map((attachment) =>
      attachmentName(attachment.path),
    );
    if (!content && attachments.length === 0) continue;
    if (message.role === "user") turns.push({ role: "user", content, attachments });
    else if (message.role === "assistant" && content) {
      turns.push({ role: "assistant", content, attachments: [] });
    }
  }
  return turns;
}

export function buildSessionMarkdown({ session, messages, artifacts }: SessionExportInput): string {
  const lines: string[] = [`# ${session.title || "未命名会话"}`, ""];
  lines.push(`> 导出自 OpenWork · ${formatNow()}`, "");
  for (const turn of visibleTurns(messages)) {
    lines.push(turn.role === "user" ? "## 用户" : "## 助手", "");
    if (turn.content) lines.push(turn.content, "");
    if (turn.attachments.length > 0) {
      lines.push(`附件：${turn.attachments.join("、")}`, "");
    }
  }
  if (artifacts.length > 0) {
    lines.push("## 产物", "");
    for (const artifact of artifacts) {
      lines.push(`- ${artifact.name}（${artifact.relativePath}）`);
    }
    lines.push("");
  }
  return `${lines.join("\n").trimEnd()}\n`;
}

function renderMarkdownHtml(content: string): string {
  return renderToStaticMarkup(
    <ReactMarkdown
      remarkPlugins={EXPORT_PLUGINS}
      components={{
        a({ href, children }) {
          return (
            <a href={href} target="_blank" rel="noreferrer">
              {children}
            </a>
          );
        },
      }}
    >
      {content}
    </ReactMarkdown>,
  );
}

const HTML_STYLE = `
:root { color-scheme: light; }
* { box-sizing: border-box; }
body { margin: 0; background: #f4f2ed; color: #1f2328; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif; font-size: 14px; line-height: 1.7; }
main { max-width: 820px; margin: 0 auto; padding: 48px 28px 72px; }
header { border-bottom: 1px solid #dcd8cf; padding-bottom: 18px; margin-bottom: 28px; }
header h1 { margin: 0 0 8px; font-size: 24px; line-height: 1.3; letter-spacing: -0.01em; }
header .meta { margin: 0; color: #6b7280; font-size: 12px; }
.turn { margin: 0 0 22px; padding: 16px 18px; border-radius: 14px; border: 1px solid #e3dfd7; background: #ffffff; }
.turn.user { background: #f7f8fb; border-color: #dfe4ee; }
.turn .role { margin-bottom: 8px; font-size: 11px; font-weight: 600; letter-spacing: 0.06em; color: #6b7280; }
.turn.user .role { color: #3f6df6; }
.turn .content > :first-child { margin-top: 0; }
.turn .content > :last-child { margin-bottom: 0; }
.turn .attachments { margin-top: 8px; color: #6b7280; font-size: 12px; }
.content h1, .content h2, .content h3 { line-height: 1.35; margin: 1.2em 0 0.5em; }
.content h1 { font-size: 20px; }
.content h2 { font-size: 17px; }
.content h3 { font-size: 15px; }
.content p { margin: 0.65em 0; }
.content ul, .content ol { padding-left: 1.4em; margin: 0.65em 0; }
.content code { font-family: "SF Mono", Menlo, Consolas, monospace; font-size: 0.88em; background: #f2f3f5; border-radius: 4px; padding: 1px 4px; }
.content pre { background: #f6f8fa; border: 1px solid #e5e7eb; border-radius: 10px; padding: 12px 14px; overflow-x: auto; }
.content pre code { background: transparent; padding: 0; font-size: 12px; line-height: 1.6; }
.content blockquote { margin: 0.7em 0; padding-left: 14px; border-left: 3px solid #dcd8cf; color: #57606a; }
.content table { border-collapse: collapse; width: 100%; margin: 0.8em 0; font-size: 13px; }
.content th, .content td { border: 1px solid #e5e7eb; padding: 6px 10px; text-align: left; vertical-align: top; }
.content th { background: #f6f8fa; }
.content img { max-width: 100%; border-radius: 8px; }
.artifacts { margin-top: 32px; padding-top: 18px; border-top: 1px solid #dcd8cf; }
.artifacts h2 { font-size: 14px; margin: 0 0 10px; }
.artifacts ul { margin: 0; padding-left: 1.2em; }
.artifacts li { margin: 4px 0; }
.artifacts .path { color: #6b7280; font-family: "SF Mono", Menlo, Consolas, monospace; font-size: 12px; }
@media print {
  body { background: #ffffff; }
  main { max-width: none; padding: 0; }
  .turn { break-inside: avoid; }
}
`;

export function buildSessionHtml(input: SessionExportInput): string {
  const { session, messages, artifacts } = input;
  const title = escapeHtml(session.title || "未命名会话");
  const turns = visibleTurns(messages)
    .map((turn) => {
      const contentHtml = turn.content
        ? `<div class="content">${renderMarkdownHtml(turn.content)}</div>`
        : "";
      const attachmentsHtml =
        turn.attachments.length > 0
          ? `<div class="attachments">附件：${turn.attachments.map(escapeHtml).join("、")}</div>`
          : "";
      return `<section class="turn ${turn.role}"><div class="role">${turn.role === "user" ? "用户" : "助手"}</div>${contentHtml}${attachmentsHtml}</section>`;
    })
    .join("\n");
  const artifactsHtml =
    artifacts.length > 0
      ? `<section class="artifacts"><h2>产物</h2><ul>${artifacts
          .map(
            (artifact) =>
              `<li>${escapeHtml(artifact.name)} <span class="path">${escapeHtml(artifact.relativePath)}</span></li>`,
          )
          .join("")}</ul></section>`
      : "";
  return `<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${title}</title>
<style>${HTML_STYLE}</style>
</head>
<body>
<main>
<header><h1>${title}</h1><p class="meta">导出自 OpenWork · ${formatNow()}</p></header>
${turns}
${artifactsHtml}
</main>
</body>
</html>
`;
}

/// Opens the browser print dialog for the export document; users can save it as PDF.
export function printExportHtml(html: string): boolean {
  try {
    const iframe = document.createElement("iframe");
    iframe.setAttribute("aria-hidden", "true");
    iframe.style.cssText = "position:fixed;right:0;bottom:0;width:0;height:0;border:0;";
    iframe.srcdoc = html;
    iframe.onload = () => {
      try {
        iframe.contentWindow?.focus();
        iframe.contentWindow?.print();
      } catch {
        // Keep silent; the caller already notified the user.
      }
      window.setTimeout(() => iframe.remove(), 60_000);
    };
    document.body.appendChild(iframe);
    return true;
  } catch {
    return false;
  }
}

export async function copyPlainText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    const area = document.createElement("textarea");
    area.value = text;
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    return ok;
  }
}
