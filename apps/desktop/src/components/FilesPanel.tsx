import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type UIEvent as ReactUIEvent,
} from "react";
import {
  AlertTriangle,
  ChevronRight,
  ExternalLink,
  File,
  FileCode,
  FileImage,
  FilePlus2,
  FileText,
  Folder,
  FolderOpen,
  Loader2,
  RefreshCw,
  Save,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import type { WorkspaceEntry } from "../lib/types";
import { cn, errorMessage, fileExtension, formatBytes } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";

type PendingAction = { kind: "open"; path: string } | { kind: "close" };

const TEXT_EXTENSIONS = ["md", "markdown", "txt", "rst"];
const CODE_EXTENSIONS = [
  "json",
  "js",
  "jsx",
  "ts",
  "tsx",
  "py",
  "rs",
  "go",
  "sh",
  "bash",
  "zsh",
  "css",
  "scss",
  "html",
  "htm",
  "xml",
  "yml",
  "yaml",
  "toml",
  "csv",
  "sql",
  "java",
  "c",
  "cpp",
  "h",
];
const IMAGE_EXTENSIONS = ["png", "jpg", "jpeg", "gif", "svg", "webp", "ico", "bmp"];

function entryIcon(name: string) {
  const ext = fileExtension(name);
  if (TEXT_EXTENSIONS.includes(ext)) return FileText;
  if (CODE_EXTENSIONS.includes(ext)) return FileCode;
  if (IMAGE_EXTENSIONS.includes(ext)) return FileImage;
  return File;
}

interface TreeNodesProps {
  dirPath: string;
  depth: number;
  dirs: Record<string, WorkspaceEntry[]>;
  expanded: Set<string>;
  loadingDirs: Set<string>;
  activePath: string | null;
  onToggle: (entry: WorkspaceEntry) => void;
  onOpen: (path: string) => void;
}

function TreeNodes({
  dirPath,
  depth,
  dirs,
  expanded,
  loadingDirs,
  activePath,
  onToggle,
  onOpen,
}: TreeNodesProps) {
  const entries = dirs[dirPath];
  if (!entries) {
    if (depth === 0) return null;
    if (!loadingDirs.has(dirPath)) return null;
    return (
      <div
        className="flex items-center gap-1.5 py-1.5 text-[11.5px] text-faint"
        style={{ paddingLeft: 28 + depth * 14 }}
      >
        <Loader2 className="size-3 animate-spin" />
        加载中…
      </div>
    );
  }
  return (
    <div className="space-y-0.5">
      {entries.map((entry) => {
        const paddingLeft = 10 + depth * 14;
        if (entry.kind === "dir") {
          const open = expanded.has(entry.path);
          return (
            <div key={entry.path}>
              <button
                type="button"
                onClick={() => onToggle(entry)}
                style={{ paddingLeft }}
                className="flex w-full items-center gap-1.5 rounded-lg py-1.5 pr-2 text-left text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas"
              >
                <ChevronRight
                  className={cn(
                    "size-3.5 shrink-0 text-faint transition-transform",
                    open && "rotate-90",
                  )}
                  strokeWidth={2}
                />
                {open ? (
                  <FolderOpen className="size-3.5 shrink-0 text-amber" strokeWidth={1.8} />
                ) : (
                  <Folder className="size-3.5 shrink-0 text-amber" strokeWidth={1.8} />
                )}
                <span className="truncate">{entry.name}</span>
              </button>
              {open && (
                <TreeNodes
                  dirPath={entry.path}
                  depth={depth + 1}
                  dirs={dirs}
                  expanded={expanded}
                  loadingDirs={loadingDirs}
                  activePath={activePath}
                  onToggle={onToggle}
                  onOpen={onOpen}
                />
              )}
            </div>
          );
        }
        const Icon = entryIcon(entry.name);
        const active = activePath === entry.path;
        return (
          <button
            key={entry.path}
            type="button"
            onClick={() => onOpen(entry.path)}
            title={entry.path}
            style={{ paddingLeft: paddingLeft + 20 }}
            className={cn(
              "flex w-full items-center gap-1.5 rounded-lg py-1.5 pr-2 text-left text-[12.5px] transition",
              active ? "bg-brand-soft font-semibold text-brand" : "text-ink-soft hover:bg-canvas",
            )}
          >
            <Icon
              className={cn("size-3.5 shrink-0", active ? "text-brand" : "text-muted")}
              strokeWidth={1.8}
            />
            <span className="min-w-0 flex-1 truncate">{entry.name}</span>
            <span className="shrink-0 text-[10px] text-faint">
              {formatBytes(entry.size ?? 0)}
            </span>
          </button>
        );
      })}
    </div>
  );
}

export function FilesPanel({ active }: { active: boolean }) {
  const bootstrap = useAppStore((state) => state.bootstrap);
  const openWorkspaceDialog = useAppStore((state) => state.openWorkspaceDialog);
  const activeWorkspace =
    bootstrap?.workspaces.find((item) => item.id === bootstrap.activeWorkspaceId) ?? null;
  const workspace = activeWorkspace?.folders.join(" · ") ?? "";
  const rootName = activeWorkspace?.name || "工作区";
  const multiFolder = (activeWorkspace?.folders.length ?? 0) > 1;
  const workspaceKey = activeWorkspace?.id ?? "";

  const [dirs, setDirs] = useState<Record<string, WorkspaceEntry[]>>({});
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [loadingDirs, setLoadingDirs] = useState<Set<string>>(new Set());
  const [treeError, setTreeError] = useState<string | null>(null);

  const [activePath, setActivePath] = useState<string | null>(null);
  const [savedContent, setSavedContent] = useState("");
  const [draft, setDraft] = useState("");
  const [fileLoading, setFileLoading] = useState(false);
  const [fileError, setFileError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [savedAt, setSavedAt] = useState<number | null>(null);
  const [pending, setPending] = useState<PendingAction | null>(null);

  const [creating, setCreating] = useState(false);
  const [newPath, setNewPath] = useState("");
  const [createError, setCreateError] = useState<string | null>(null);
  const [creatingBusy, setCreatingBusy] = useState(false);

  const openSeq = useRef(0);
  const gutterRef = useRef<HTMLDivElement>(null);

  const dirty = activePath !== null && !fileError && draft !== savedContent;
  const lineCount = useMemo(() => draft.split("\n").length, [draft]);

  const loadDir = useCallback(async (path: string) => {
    setLoadingDirs((prev) => new Set(prev).add(path));
    try {
      const listing = await api.listWorkspaceDir(path || undefined);
      setDirs((prev) => ({ ...prev, [path]: listing.entries }));
      setTreeError(null);
    } catch (error) {
      setTreeError(errorMessage(error));
    } finally {
      setLoadingDirs((prev) => {
        const next = new Set(prev);
        next.delete(path);
        return next;
      });
    }
  }, []);

  useEffect(() => {
    setDirs({});
    setExpanded(new Set());
    setLoadingDirs(new Set());
    setTreeError(null);
    setActivePath(null);
    setSavedContent("");
    setDraft("");
    setFileError(null);
    setSaveError(null);
    setSavedAt(null);
    setPending(null);
    setCreating(false);
    setNewPath("");
    setCreateError(null);
    if (workspaceKey) void loadDir("");
  }, [workspaceKey, loadDir]);

  const refreshTree = useCallback(async () => {
    const paths = ["", ...Array.from(expanded)];
    await Promise.all(paths.map((path) => loadDir(path)));
  }, [expanded, loadDir]);

  const toggleDir = (entry: WorkspaceEntry) => {
    const path = entry.path;
    const willOpen = !expanded.has(path);
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(path)) next.delete(path);
      else next.add(path);
      return next;
    });
    if (willOpen && !dirs[path]) void loadDir(path);
  };

  const doOpenFile = useCallback(async (path: string) => {
    const seq = ++openSeq.current;
    setPending(null);
    setActivePath(path);
    setFileLoading(true);
    setFileError(null);
    setSaveError(null);
    setSavedAt(null);
    setSavedContent("");
    setDraft("");
    try {
      const file = await api.readWorkspaceFile(path);
      if (openSeq.current !== seq) return;
      setSavedContent(file.content);
      setDraft(file.content);
    } catch (error) {
      if (openSeq.current !== seq) return;
      setFileError(errorMessage(error));
    } finally {
      if (openSeq.current === seq) setFileLoading(false);
    }
  }, []);

  const openFile = (path: string) => {
    if (path === activePath) return;
    if (dirty) {
      setPending({ kind: "open", path });
      return;
    }
    void doOpenFile(path);
  };

  const closeFile = () => {
    setPending(null);
    setActivePath(null);
    setSavedContent("");
    setDraft("");
    setFileError(null);
    setSaveError(null);
    setSavedAt(null);
  };

  const handleSave = useCallback(async (): Promise<boolean> => {
    if (!activePath || fileError || saving) return false;
    if (draft === savedContent) return true;
    setSaving(true);
    setSaveError(null);
    try {
      await api.writeWorkspaceFile(activePath, draft);
      setSavedContent(draft);
      setSavedAt(Date.now());
      void refreshTree();
      return true;
    } catch (error) {
      setSaveError(errorMessage(error));
      return false;
    } finally {
      setSaving(false);
    }
  }, [activePath, draft, fileError, refreshTree, savedContent, saving]);

  const requestCloseFile = () => {
    if (dirty) {
      setPending({ kind: "close" });
      return;
    }
    closeFile();
  };

  const confirmSaveAndContinue = async () => {
    if (!pending) return;
    const action = pending;
    const ok = await handleSave();
    if (!ok) return;
    if (action.kind === "open") await doOpenFile(action.path);
    else closeFile();
  };

  const discardAndContinue = () => {
    if (!pending) return;
    const action = pending;
    setPending(null);
    if (action.kind === "open") void doOpenFile(action.path);
    else closeFile();
  };

  const openExternal = async () => {
    if (!activePath) return;
    try {
      await api.openWorkspaceFile(activePath);
    } catch (error) {
      setSaveError(errorMessage(error));
    }
  };

  const submitCreate = async () => {
    const path = newPath.trim().replace(/^\/+/, "");
    if (!path || creatingBusy) return;
    if (path.endsWith("/")) {
      setCreateError("请填写完整的文件名");
      return;
    }
    setCreatingBusy(true);
    setCreateError(null);
    try {
      const result = await api.createWorkspaceFile(path);
      setCreating(false);
      setNewPath("");
      await refreshTree();
      openFile(result.path);
    } catch (error) {
      setCreateError(errorMessage(error));
    } finally {
      setCreatingBusy(false);
    }
  };

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (!active) return;
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "s") {
        event.preventDefault();
        if (dirty) void handleSave();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [active, dirty, handleSave]);

  const onEditorKeyDown = (event: ReactKeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key === "Tab") {
      event.preventDefault();
      const element = event.currentTarget;
      element.setRangeText("  ", element.selectionStart, element.selectionEnd, "end");
      setDraft(element.value);
    }
  };

  const onEditorScroll = (event: ReactUIEvent<HTMLTextAreaElement>) => {
    if (gutterRef.current) gutterRef.current.scrollTop = event.currentTarget.scrollTop;
  };

  if (!activeWorkspace) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 px-8 text-center">
        <span className="flex size-11 items-center justify-center rounded-2xl border border-line bg-white text-muted">
          <FolderOpen className="size-5" strokeWidth={1.6} />
        </span>
        <div className="text-[12.5px] font-semibold text-ink-soft">还没有工作区</div>
        <button
          type="button"
          onClick={openWorkspaceDialog}
          className="rounded-xl border border-line bg-white px-3 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
        >
          新建工作区
        </button>
      </div>
    );
  }

  return (
    <div className="flex h-full min-h-0 flex-col bg-surface">
      <div className="flex h-10 shrink-0 items-center justify-between gap-2 border-b border-line/80 px-2.5">
        <div className="flex min-w-0 items-center gap-1.5" title={workspace || rootName}>
          <FolderOpen className="size-3.5 shrink-0 text-amber" strokeWidth={1.8} />
          <span className="truncate text-[12px] font-medium text-ink-soft">{rootName}</span>
        </div>
        <div className="flex shrink-0 items-center gap-0.5">
          <button
            type="button"
            onClick={() => void refreshTree()}
            title="刷新文件列表"
            aria-label="刷新文件列表"
            className="flex size-7 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
          >
            <RefreshCw className="size-3.5" strokeWidth={1.9} />
          </button>
          <button
            type="button"
            onClick={() => {
              setCreating(true);
              setNewPath("");
              setCreateError(null);
            }}
            title="新建文本文件"
            aria-label="新建文本文件"
            className="flex size-7 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
          >
            <FilePlus2 className="size-3.5" strokeWidth={1.9} />
          </button>
        </div>
      </div>

      {creating && (
        <div className="shrink-0 border-b border-line/70 px-2.5 py-2">
          <input
            autoFocus
            value={newPath}
            onChange={(event) => setNewPath(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter") {
                event.preventDefault();
                void submitCreate();
              } else if (event.key === "Escape") {
                event.stopPropagation();
                event.preventDefault();
                setCreating(false);
                setCreateError(null);
              }
            }}
            placeholder={multiFolder ? "文件夹标签/reports/notes.md" : "如 reports/notes.md"}
            spellCheck={false}
            autoCapitalize="off"
            aria-label="新文件路径"
            disabled={creatingBusy}
            className="w-full rounded-lg border border-line-strong/70 bg-white px-2.5 py-1.5 font-mono text-[11.5px] text-ink outline-none transition placeholder:text-faint focus:border-brand/45 disabled:opacity-60"
          />
          {createError && (
            <p className="mt-1 break-words text-[11px] leading-4 text-danger">{createError}</p>
          )}
        </div>
      )}

      <div
        className={cn(
          "scroll-thin min-h-0 overflow-y-auto px-2 pb-2 pt-1.5",
          activePath ? "max-h-[220px] shrink-0 border-b border-line/70" : "flex-1",
        )}
      >
        {treeError ? (
          <div className="mx-1 mt-1 rounded-xl bg-danger-soft px-3 py-2.5 text-[11.5px] leading-[1.6] text-danger">
            {treeError}
            <button
              type="button"
              onClick={() => void loadDir("")}
              className="mt-1.5 block font-medium underline underline-offset-2"
            >
              重试
            </button>
          </div>
        ) : dirs[""] === undefined ? (
          <div className="flex items-center justify-center gap-1.5 py-8 text-[12px] text-faint">
            <Loader2 className="size-3.5 animate-spin" />
            读取中…
          </div>
        ) : dirs[""].length === 0 && !creating ? (
          <div className="px-3 py-8 text-center">
            <p className="text-[12px] leading-5 text-muted">工作区还是空的</p>
            <button
              type="button"
              onClick={() => setCreating(true)}
              className="mt-2 text-[11.5px] font-medium text-brand hover:underline"
            >
              新建一个文件
            </button>
          </div>
        ) : (
          <TreeNodes
            dirPath=""
            depth={0}
            dirs={dirs}
            expanded={expanded}
            loadingDirs={loadingDirs}
            activePath={activePath}
            onToggle={toggleDir}
            onOpen={openFile}
          />
        )}
      </div>

      {activePath && (
        <section className="flex min-h-0 flex-1 flex-col bg-surface">
          <div className="flex h-9 shrink-0 items-center justify-between gap-2 border-b border-line/80 px-2">
            <div className="flex min-w-0 items-center gap-1.5">
              <span
                className="truncate font-mono text-[11.5px] font-medium text-ink"
                title={activePath}
              >
                {activePath}
              </span>
              {dirty ? (
                <span className="shrink-0 rounded-full bg-amber-soft px-1.5 py-0.5 text-[10px] font-medium text-amber">
                  未保存
                </span>
              ) : savedAt !== null ? (
                <span className="shrink-0 rounded-full bg-brand-soft px-1.5 py-0.5 text-[10px] font-medium text-brand">
                  已保存
                </span>
              ) : null}
            </div>
            <div className="flex shrink-0 items-center gap-0.5">
              <button
                type="button"
                onClick={() => void openExternal()}
                title="用系统默认程序打开"
                aria-label="用系统默认程序打开"
                className="flex size-7 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
              >
                <ExternalLink className="size-3.5" strokeWidth={1.8} />
              </button>
              <button
                type="button"
                onClick={() => void handleSave()}
                disabled={!dirty || saving || !!fileError}
                title="保存（⌘S）"
                aria-label="保存文件"
                className={cn(
                  "flex size-7 items-center justify-center rounded-lg transition",
                  dirty && !saving && !fileError
                    ? "bg-brand text-white hover:bg-brand-strong"
                    : "text-faint",
                )}
              >
                {saving ? (
                  <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />
                ) : (
                  <Save className="size-3.5" strokeWidth={1.9} />
                )}
              </button>
              <button
                type="button"
                onClick={requestCloseFile}
                title="关闭文件"
                aria-label="关闭文件"
                className="flex size-7 items-center justify-center rounded-lg text-muted transition hover:bg-canvas hover:text-ink"
              >
                <X className="size-3.5" strokeWidth={1.9} />
              </button>
            </div>
          </div>

          {pending && (
            <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-amber/25 bg-amber-soft px-2.5 py-2 text-[11.5px] text-amber">
              <span>
                {pending.kind === "close" ? "有未保存的修改，确定关闭？" : "有未保存的修改，保存后再切换？"}
              </span>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => void confirmSaveAndContinue()}
                  disabled={saving}
                  className="rounded-lg bg-brand px-2 py-0.5 text-[11px] font-semibold text-white transition hover:bg-brand-strong disabled:opacity-60"
                >
                  {pending.kind === "close" ? "保存并关闭" : "保存并打开"}
                </button>
                <button
                  type="button"
                  onClick={discardAndContinue}
                  className="rounded-lg px-2 py-0.5 text-[11px] font-medium text-amber transition hover:bg-white/60"
                >
                  {pending.kind === "close" ? "放弃并关闭" : "放弃修改"}
                </button>
                <button
                  type="button"
                  onClick={() => setPending(null)}
                  className="rounded-lg px-2 py-0.5 text-[11px] font-medium text-muted transition hover:bg-white/60"
                >
                  取消
                </button>
              </div>
            </div>
          )}

          {saveError && (
            <div className="flex shrink-0 items-center justify-between gap-2 border-b border-danger/20 bg-danger-soft px-2.5 py-2 text-[11.5px] text-danger">
              <span className="min-w-0 break-words">{saveError}</span>
              <button
                type="button"
                onClick={() => setSaveError(null)}
                aria-label="关闭错误提示"
                className="shrink-0 rounded-md p-1 transition hover:bg-white/50"
              >
                <X className="size-3.5" />
              </button>
            </div>
          )}

          <div className="flex min-h-0 flex-1">
            {fileLoading ? (
              <div className="flex flex-1 items-center justify-center gap-2 text-[12px] text-muted">
                <Loader2 className="size-4 animate-spin" />
                正在读取文件…
              </div>
            ) : fileError ? (
              <div className="flex flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
                <span className="flex size-10 items-center justify-center rounded-2xl bg-amber-soft text-amber">
                  <AlertTriangle className="size-4.5" strokeWidth={1.8} />
                </span>
                <div>
                  <p className="text-[12.5px] font-semibold text-ink">无法在编辑器中打开</p>
                  <p className="mt-1 break-words text-[11.5px] leading-[1.65] text-muted">
                    {fileError}
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() => void openExternal()}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-line-strong/70 bg-white px-3 py-1.5 text-[11.5px] font-medium text-ink-soft transition hover:border-brand/35 hover:text-ink"
                >
                  <ExternalLink className="size-3.5" strokeWidth={1.8} />
                  用系统程序打开
                </button>
              </div>
            ) : (
              <>
                {lineCount <= 5000 && (
                  <div
                    ref={gutterRef}
                    aria-hidden="true"
                    className="w-[42px] shrink-0 overflow-hidden border-r border-line bg-panel/70 py-2.5 text-right font-mono text-[11px] leading-5 text-faint select-none"
                  >
                    {Array.from({ length: lineCount }, (_, index) => (
                      <div key={index} className="px-2">
                        {index + 1}
                      </div>
                    ))}
                  </div>
                )}
                <textarea
                  value={draft}
                  onChange={(event) => {
                    setDraft(event.target.value);
                    if (saveError) setSaveError(null);
                  }}
                  onKeyDown={onEditorKeyDown}
                  onScroll={onEditorScroll}
                  wrap="off"
                  spellCheck={false}
                  autoCapitalize="off"
                  autoCorrect="off"
                  aria-label={`编辑 ${activePath}`}
                  className="scroll-thin min-h-0 min-w-0 flex-1 resize-none overflow-auto whitespace-pre bg-surface px-3 py-2.5 font-mono text-[12px] leading-5 text-ink outline-none"
                />
              </>
            )}
          </div>

          {!fileLoading && !fileError && (
            <div className="flex shrink-0 items-center justify-between gap-2 border-t border-line bg-panel/60 px-2.5 py-1.5 text-[10.5px] text-faint">
              <span className="truncate">UTF-8</span>
              <span className="shrink-0">
                {lineCount} 行 · {draft.length.toLocaleString()} 字符
              </span>
            </div>
          )}
        </section>
      )}
    </div>
  );
}
