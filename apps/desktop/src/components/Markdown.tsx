import {
  memo,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import ReactMarkdown, { type Components, type Options } from "react-markdown";
import remarkGfm from "remark-gfm";
import { Check, Copy } from "lucide-react";
import { api } from "../lib/api";
import { getResolvedTheme, subscribeResolvedTheme } from "../lib/theme";
import { cn } from "../lib/utils";
import { HIGHLIGHT_CLASS } from "./Highlight";

const REMARK_PLUGINS = [remarkGfm];

interface HastNode {
  type: string;
  value?: string;
  tagName?: string;
  properties?: Record<string, unknown>;
  children?: HastNode[];
}

const HIGHLIGHT_SKIP_TAGS = new Set(["code", "pre"]);

function splitHighlightedText(value: string, needle: string): HastNode[] {
  const lower = value.toLowerCase();
  const parts: HastNode[] = [];
  let start = 0;
  let index = lower.indexOf(needle);
  if (index === -1) return [{ type: "text", value }];
  while (index !== -1) {
    if (index > start) parts.push({ type: "text", value: value.slice(start, index) });
    parts.push({
      type: "element",
      tagName: "mark",
      properties: {},
      children: [{ type: "text", value: value.slice(index, index + needle.length) }],
    });
    start = index + needle.length;
    index = lower.indexOf(needle, start);
  }
  if (start < value.length) parts.push({ type: "text", value: value.slice(start) });
  return parts;
}

function highlightTree(node: HastNode, needle: string, skip = false) {
  if (!node.children) return;
  const next: HastNode[] = [];
  for (const child of node.children) {
    if (child.type === "text" && child.value !== undefined && !skip) {
      next.push(...splitHighlightedText(child.value, needle));
      continue;
    }
    const childSkip =
      skip || (child.type === "element" && HIGHLIGHT_SKIP_TAGS.has(child.tagName ?? ""));
    highlightTree(child, needle, childSkip);
    next.push(child);
  }
  node.children = next;
}

function rehypeHighlightQuery(options: { query: string }) {
  const needle = options.query.trim().toLowerCase();
  return (tree: HastNode) => {
    if (needle) highlightTree(tree, needle);
  };
}

function textFromChildren(children: ReactNode): string {
  if (typeof children === "string" || typeof children === "number") return String(children);
  if (Array.isArray(children)) return children.map(textFromChildren).join("");
  if (children && typeof children === "object" && "props" in children) {
    const props = (children as { props?: { children?: ReactNode } }).props;
    return textFromChildren(props?.children);
  }
  return "";
}

const SUPPORTED_LANGS = new Set([
  "bash",
  "css",
  "html",
  "java",
  "javascript",
  "json",
  "jsx",
  "markdown",
  "python",
  "rust",
  "sql",
  "tsx",
  "typescript",
  "yaml",
]);

function normalizeLang(lang: string): string {
  const value = lang.trim().toLowerCase();
  if (!value) return "text";
  const aliases: Record<string, string> = {
    shell: "bash",
    sh: "bash",
    zsh: "bash",
    console: "bash",
    js: "javascript",
    ts: "typescript",
    py: "python",
    md: "markdown",
    yml: "yaml",
    jsonc: "json",
  };
  const normalized = aliases[value] ?? value;
  return SUPPORTED_LANGS.has(normalized) ? normalized : "text";
}

type Highlighter = Awaited<ReturnType<typeof import("shiki/core")["createHighlighterCore"]>>;

let highlighterPromise: Promise<Highlighter> | null = null;

function loadHighlighter(): Promise<Highlighter> {
  if (!highlighterPromise) {
    highlighterPromise = (async () => {
      const [{ createHighlighterCore }, { createJavaScriptRegexEngine }] = await Promise.all([
        import("shiki/core"),
        import("shiki/engine/javascript"),
      ]);
      return createHighlighterCore({
        themes: [
          import("shiki/themes/github-light.mjs"),
          import("shiki/themes/github-dark.mjs"),
        ],
        langs: [
          import("shiki/langs/bash.mjs"),
          import("shiki/langs/css.mjs"),
          import("shiki/langs/html.mjs"),
          import("shiki/langs/java.mjs"),
          import("shiki/langs/javascript.mjs"),
          import("shiki/langs/json.mjs"),
          import("shiki/langs/jsx.mjs"),
          import("shiki/langs/markdown.mjs"),
          import("shiki/langs/python.mjs"),
          import("shiki/langs/rust.mjs"),
          import("shiki/langs/sql.mjs"),
          import("shiki/langs/tsx.mjs"),
          import("shiki/langs/typescript.mjs"),
          import("shiki/langs/yaml.mjs"),
        ],
        engine: createJavaScriptRegexEngine(),
      });
    })().catch((error) => {
      highlighterPromise = null;
      throw error;
    });
  }
  return highlighterPromise;
}

function CodeBlock({ code, lang }: { code: string; lang: string }) {
  const [html, setHtml] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const timerRef = useRef<number | null>(null);
  const normalized = useMemo(() => normalizeLang(lang), [lang]);
  const resolvedTheme = useSyncExternalStore(subscribeResolvedTheme, getResolvedTheme);

  useEffect(() => {
    let cancelled = false;
    setHtml(null);
    if (normalized === "text") return;
    loadHighlighter()
      .then((highlighter) => {
        if (cancelled) return null;
        try {
          return highlighter.codeToHtml(code, {
            lang: normalized,
            theme: resolvedTheme === "dark" ? "github-dark" : "github-light",
          });
        } catch {
          return null;
        }
      })
      .then((result) => {
        if (!cancelled) setHtml(result);
      })
      .catch(() => {
        if (!cancelled) setHtml(null);
      });
    return () => {
      cancelled = true;
    };
  }, [code, normalized, resolvedTheme]);

  useEffect(
    () => () => {
      if (timerRef.current) window.clearTimeout(timerRef.current);
    },
    [],
  );

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      if (timerRef.current) window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => setCopied(false), 1600);
    } catch {
      // Clipboard permission can be unavailable; keep the button silent.
    }
  };

  const label = normalized === "text" ? "文本" : normalized;

  return (
    <div className="my-3 overflow-hidden rounded-xl border border-line bg-panel">
      <div className="flex items-center justify-between border-b border-line/80 bg-canvas py-1.5 pl-3.5 pr-2">
        <span className="font-mono text-[10.5px] font-medium uppercase tracking-[0.08em] text-muted">
          {label}
        </span>
        <button
          type="button"
          onClick={() => void copy()}
          aria-label="复制代码"
          className="flex items-center gap-1 rounded-lg px-2 py-1 text-[11px] font-medium text-muted transition hover:bg-surface hover:text-ink"
        >
          {copied ? (
            <>
              <Check className="size-3 text-brand" strokeWidth={2.2} />
              已复制
            </>
          ) : (
            <>
              <Copy className="size-3" strokeWidth={1.9} />
              复制
            </>
          )}
        </button>
      </div>
      {html ? (
        <div className="code-body scroll-thin" dangerouslySetInnerHTML={{ __html: html }} />
      ) : (
        <div className="code-body scroll-thin">
          <pre>
            <code>{code}</code>
          </pre>
        </div>
      )}
    </div>
  );
}

const markdownComponents: Components = {
  pre({ children }) {
    const child = Array.isArray(children) ? children[0] : children;
    let lang = "";
    let code = "";
    if (child && typeof child === "object" && "props" in child) {
      const props = (child as { props?: { className?: string; children?: ReactNode } }).props;
      lang = /language-([\w+#.-]+)/.exec(props?.className ?? "")?.[1] ?? "";
      code = textFromChildren(props?.children);
    } else {
      code = textFromChildren(children);
    }
    return <CodeBlock code={code.replace(/\n$/, "")} lang={lang} />;
  },
  code({ className, children }) {
    return <code className={cn("inline-code", className)}>{children}</code>;
  },
  a({ href, children }) {
    return (
      <a
        href={href}
        onClick={(event) => {
          event.preventDefault();
          if (href) void api.openExternal(href).catch(() => undefined);
        }}
      >
        {children}
      </a>
    );
  },
  table({ children }) {
    return (
      <div className="scroll-thin my-3 overflow-x-auto rounded-xl border border-line bg-surface">
        <table>{children}</table>
      </div>
    );
  },
  img({ alt }) {
    return <span className="text-[12px] text-muted">［图片{alt ? `：${alt}` : ""}］</span>;
  },
  mark({ children }) {
    return <mark className={HIGHLIGHT_CLASS}>{children}</mark>;
  },
};

interface MarkdownProps {
  content: string;
  className?: string;
  highlight?: string;
}

export const Markdown = memo(function Markdown({ content, className, highlight }: MarkdownProps) {
  const rehypePlugins = useMemo<Options["rehypePlugins"]>(
    () =>
      highlight?.trim()
        ? ([[rehypeHighlightQuery, { query: highlight }]] as unknown as Options["rehypePlugins"])
        : undefined,
    [highlight],
  );
  return (
    <div className={cn("markdown", className)}>
      <ReactMarkdown
        remarkPlugins={REMARK_PLUGINS}
        rehypePlugins={rehypePlugins}
        components={markdownComponents}
      >
        {content}
      </ReactMarkdown>
    </div>
  );
});
