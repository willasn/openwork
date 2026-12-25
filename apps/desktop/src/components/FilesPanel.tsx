import {
  Suspense,
  lazy,
  useCallback,
  useEffect,
  useImperativeHandle,
  useMemo,
  type Ref,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import {
  AlertTriangle,
  ChevronRight,
  ExternalLink,
  File,
  FileCode,
  FileImage,
  Ellipsis,
  FileText,
  Folder,
  FolderOpen,
  GitFork,
  ListTree,
  Loader2,
  Save,
  X,
} from "lucide-react";
import { api } from "../lib/api";
import type { WorkspaceEntry } from "../lib/types";
import { cn, errorMessage, fileExtension, formatBytes } from "../lib/utils";
import { useAppStore } from "../store/useAppStore";
import { FileOpenMenu, type FileOpenMode } from "./FileOpenMenu";
import { Modal } from "./Modal";
import { WorkspaceMenu } from "./WorkspaceMenu";

const CodeEditor = lazy(() =>
  import("./CodeEditor").then((module) => ({ default: module.CodeEditor })),
);

type PendingAction = { kind: "open"; path: string } | { kind: "close" | "closeTab" };
export type FilesPanelHandle = { requestCloseTab: () => void };

type FileMenuState = { x: number; y: number; entry: WorkspaceEntry };

async function copyText(text: string): Promise<boolean> {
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

const TREE_COLLAPSED_KEY = "openwork.filesTreeCollapsed";
const TREE_WIDTH_KEY = "openwork.filesTreeWidth";
const DEFAULT_TREE_WIDTH = 176;
const MIN_TREE_WIDTH = 140;
const MIN_EDITOR_WIDTH = 180;

function readTreeCollapsed(): boolean {
  try {
    return window.localStorage.getItem(TREE_COLLAPSED_KEY) === "1";
  } catch {
    return false;
  }
}

function readTreeWidth(): number {
  try {
    const stored = Number(window.localStorage.getItem(TREE_WIDTH_KEY));
    if (Number.isFinite(stored) && stored >= MIN_TREE_WIDTH) return stored;
  } catch {
    // storage may be unavailable
  }
  return DEFAULT_TREE_WIDTH;
}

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
  selectedPath: string | null;
  compact: boolean;
  onToggle: (entry: WorkspaceEntry) => void;
  onOpen: (path: string) => void;
  onContextMenu: (entry: WorkspaceEntry, event: ReactMouseEvent) => void;
  renamingPath: string | null;
  renameValue: string;
  onRenameChange: (value: string) => void;
  onRenameCommit: () => void;
  onRenameCancel: () => void;
}

function TreeNodes({
  dirPath,
  depth,
  dirs,
  expanded,
  loadingDirs,
  activePath,
  selectedPath,
  compact,
  onToggle,
  onOpen,
  onContextMenu,
  renamingPath,
  renameValue,
  onRenameChange,
  onRenameCommit,
  onRenameCancel,
}: TreeNodesProps) {
  const entries = dirs[dirPath];
  if (!entries) {
    if (depth === 0) return null;
    if (!loadingDirs.has(dirPath)) return null;
    return (
      <div
        className="flex items-center gap-1.5 py-1 text-[11.5px] text-faint"
        style={{ paddingLeft: 28 + depth * 14 }}
      >
        <Loader2 className="size-3 animate-spin" />
        加载中…
      </div>
    );
  }
  return (
    <div>
      {entries.map((entry) => {
        const paddingLeft = 10 + depth * 14;
        if (entry.kind === "dir") {
          const open = expanded.has(entry.path);
          const selected = selectedPath === entry.path;
          if (renamingPath === entry.path) {
            return (
              <div
                key={entry.path}
                style={{ paddingLeft }}
                className={cn(
                  "flex w-full items-center gap-1.5 rounded-lg py-1 pr-1.5 text-[12.5px]",
                  selected ? "bg-rail/70 font-semibold text-ink" : "bg-canvas text-ink-soft",
                )}
              >
                <span aria-hidden="true" className="size-3.5 shrink-0" />
                <Folder className="size-3.5 shrink-0 text-amber" strokeWidth={1.8} />
                <input
                  autoFocus
                  value={renameValue}
                  onChange={(event) => onRenameChange(event.target.value)}
                  onFocus={(event) => event.currentTarget.select()}
                  onKeyDown={(event) => {
                    if (event.key === "Enter") {
                      event.preventDefault();
                      event.currentTarget.blur();
                    } else if (event.key === "Escape") {
                      event.preventDefault();
                      event.stopPropagation();
                      onRenameCancel();
                    }
                  }}
                  onBlur={onRenameCommit}
                  onContextMenu={(event) => event.stopPropagation()}
                  spellCheck={false}
                  aria-label="新文件夹名称"
                  className="min-w-0 flex-1 rounded-md border border-brand/45 bg-surface px-1.5 py-0.5 font-sans text-[12px] font-normal text-ink outline-none ring-2 ring-brand/10"
                />
              </div>
            );
          }
          return (
            <div key={entry.path}>
              <button
                type="button"
                onClick={() => onToggle(entry)}
                onContextMenu={(event) => {
                  event.preventDefault();
                  onContextMenu(entry, event);
                }}
                title={entry.path}
                style={{ paddingLeft }}
                className={cn(
                  "flex w-full items-center gap-1.5 rounded-lg py-1 pr-2 text-left text-[12.5px] font-medium transition",
                  selected
                    ? "bg-rail/70 font-semibold text-ink"
                    : "text-ink-soft hover:bg-canvas",
                )}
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
                <div className="relative">
                  <span
                    aria-hidden="true"
                    style={{ left: 17 + depth * 14 }}
                    className="pointer-events-none absolute inset-y-0 w-px bg-line/60"
                  />
                  <TreeNodes
                    dirPath={entry.path}
                    depth={depth + 1}
                    dirs={dirs}
                    expanded={expanded}
                    loadingDirs={loadingDirs}
                    activePath={activePath}
                    selectedPath={selectedPath}
                    compact={compact}
                    onToggle={onToggle}
                    onOpen={onOpen}
                    onContextMenu={onContextMenu}
                    renamingPath={renamingPath}
                    renameValue={renameValue}
                    onRenameChange={onRenameChange}
                    onRenameCommit={onRenameCommit}
                    onRenameCancel={onRenameCancel}
                  />
                </div>
              )}
            </div>
          );
        }
        const Icon = entryIcon(entry.name);
        const active = activePath === entry.path;
        if (renamingPath === entry.path) {
          return (
            <div
              key={entry.path}
              style={{ paddingLeft: paddingLeft + 20 }}
              className={cn(
                "flex w-full items-center gap-1.5 rounded-lg py-1 pr-1.5 text-[12.5px]",
                active ? "bg-brand-soft font-semibold text-brand" : "bg-canvas text-ink-soft",
              )}
            >
              <Icon
                className={cn("size-3.5 shrink-0", active ? "text-brand" : "text-muted")}
                strokeWidth={1.8}
              />
              <input
                autoFocus
                value={renameValue}
                onChange={(event) => onRenameChange(event.target.value)}
                onFocus={(event) => {
                  const dot = event.currentTarget.value.lastIndexOf(".");
                  if (dot > 0) {
                    event.currentTarget.setSelectionRange(0, dot);
                  } else {
                    event.currentTarget.select();
                  }
                }}
                onKeyDown={(event) => {
                  if (event.key === "Enter") {
                    event.preventDefault();
                    event.currentTarget.blur();
                  } else if (event.key === "Escape") {
                    event.preventDefault();
                    event.stopPropagation();
                    onRenameCancel();
                  }
                }}
                onBlur={onRenameCommit}
                onContextMenu={(event) => event.stopPropagation()}
                spellCheck={false}
                aria-label="新文件名"
                className="min-w-0 flex-1 rounded-md border border-brand/45 bg-surface px-1.5 py-0.5 font-sans text-[12px] font-normal text-ink outline-none ring-2 ring-brand/10"
              />
            </div>
          );
        }
        return (
          <button
            key={entry.path}
            type="button"
            onClick={() => onOpen(entry.path)}
            onContextMenu={(event) => {
              event.preventDefault();
              onContextMenu(entry, event);
            }}
            title={entry.path}
            style={{ paddingLeft: paddingLeft + 20 }}
            className={cn(
              "flex w-full items-center gap-1.5 rounded-lg py-1 pr-2 text-left text-[12.5px] transition",
              active ? "bg-brand-soft font-semibold text-brand" : "text-ink-soft hover:bg-canvas",
            )}
          >
            <Icon
              className={cn("size-3.5 shrink-0", active ? "text-brand" : "text-muted")}
              strokeWidth={1.8}
            />
            <span className="min-w-0 flex-1 truncate">{entry.name}</span>
            {!compact && (
              <span className="shrink-0 text-[10px] text-faint">
                {formatBytes(entry.size ?? 0)}
              </span>
            )}
          </button>
        );
      })}
    </div>
  );
}

export function FilesPanel({ active, ref }: { active: boolean; ref: Ref<FilesPanelHandle> }) {
  const closeTab = useAppStore((state) => state.closeRightPanelTab);
  const bootstrap = useAppStore((state) => state.bootstrap);
  const openWorkspaceDialog = useAppStore((state) => state.openWorkspaceDialog);
  const draftWorkspaceId = useAppStore((state) => state.draftWorkspaceId);
  const setDraftWorkspace = useAppStore((state) => state.setDraftWorkspace);
  const windowWorkspaceId = useAppStore((state) => state.windowWorkspaceId);
  const insertComposer = useAppStore((state) => state.insertComposer);
  const showToast = useAppStore((state) => state.showToast);
  const workspaceRevision = useAppStore((state) => state.workspaceRevision);
  const fileFocusRequest = useAppStore((state) => state.fileFocusRequest);
  const clearFileFocusRequest = useAppStore((state) => state.clearFileFocusRequest);
  const activeSessionId = useAppStore((state) => state.activeSessionId);
  const activeSession = useAppStore(
    (state) => state.sessions.find((session) => session.id === state.activeSessionId) ?? null,
  );
  const worktreeBranch = activeSession?.worktreeBranch ?? null;
  const workspaces = bootstrap?.workspaces ?? [];
  const contextWorkspaceId =
    activeSessionId === null ? draftWorkspaceId : (activeSession?.workspaceId ?? null);
  const activeWorkspace =
    workspaces.find((item) => item.id === contextWorkspaceId) ?? null;
  const workspace = activeWorkspace?.folders.join(" · ") ?? "";
  const rootName = activeWorkspace?.name || "工作区";
  const multiFolder = (activeWorkspace?.folders.length ?? 0) > 1;
  const workspaceKey = `${activeWorkspace?.id ?? ""}:${activeSessionId ?? ""}:${worktreeBranch ?? ""}`;
  const hasWorkspace = activeWorkspace !== null;

  const [dirs, setDirs] = useState<Record<string, WorkspaceEntry[]>>({});
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [loadingDirs, setLoadingDirs] = useState<Set<string>>(new Set());
  const [treeError, setTreeError] = useState<string | null>(null);

  const [activePath, setActivePath] = useState<string | null>(null);
  const [selectedPath, setSelectedPath] = useState<string | null>(null);
  const [savedContent, setSavedContent] = useState("");
  const [draft, setDraft] = useState("");
  const [fileLoading, setFileLoading] = useState(false);
  const [fileError, setFileError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [savedAt, setSavedAt] = useState<number | null>(null);
  const [pending, setPending] = useState<PendingAction | null>(null);

  const [creatingKind, setCreatingKind] = useState<"file" | "dir" | null>(null);
  const [createMenuOpen, setCreateMenuOpen] = useState(false);
  const [newPath, setNewPath] = useState("");
  const [createError, setCreateError] = useState<string | null>(null);
  const [creatingBusy, setCreatingBusy] = useState(false);
  const creating = creatingKind !== null;
  const createMenuRef = useRef<HTMLDivElement>(null);
  const [treeCollapsed, setTreeCollapsed] = useState(readTreeCollapsed);
  const [treeWidth, setTreeWidth] = useState(readTreeWidth);
  const [menu, setMenu] = useState<FileMenuState | null>(null);
  const [renamingPath, setRenamingPath] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState("");
  const [renameBusy, setRenameBusy] = useState(false);
  const [deleteTarget, setDeleteTarget] = useState<WorkspaceEntry | null>(null);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [searchResults, setSearchResults] = useState<WorkspaceEntry[]>([]);
  const [searchBusy, setSearchBusy] = useState(false);
  const [searchError, setSearchError] = useState<string | null>(null);
  const [searchTick, setSearchTick] = useState(0);

  useEffect(() => {
    if (!menu) return;
    const close = () => setMenu(null);
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") close();
    };
    document.addEventListener("mousedown", close);
    document.addEventListener("keydown", onKeyDown);
    window.addEventListener("resize", close);
    window.addEventListener("blur", close);
    return () => {
      document.removeEventListener("mousedown", close);
      document.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("resize", close);
      window.removeEventListener("blur", close);
    };
  }, [menu]);

  const openSeq = useRef(0);
  const bodyRef = useRef<HTMLDivElement>(null);

  const toggleTree = () => {
    setTreeCollapsed((prev) => {
      const next = !prev;
      try {
        window.localStorage.setItem(TREE_COLLAPSED_KEY, next ? "1" : "0");
      } catch {
        // storage may be unavailable
      }
      return next;
    });
  };

  const beginTreeResize = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const container = bodyRef.current;
    if (!container) return;

    event.preventDefault();
    const handle = event.currentTarget;
    const pointerId = event.pointerId;
    const startX = event.clientX;
    const startWidth = treeWidth;
    const maxWidth = Math.max(
      MIN_TREE_WIDTH,
      container.getBoundingClientRect().width - MIN_EDITOR_WIDTH,
    );
    let latest = startWidth;
    let frame = 0;

    try {
      handle.setPointerCapture(pointerId);
    } catch {
      // pointer capture is best-effort
    }
    document.body.style.cursor = "col-resize";
    document.body.style.userSelect = "none";

    const apply = () => {
      frame = 0;
      setTreeWidth(latest);
    };
    const onPointerMove = (moveEvent: PointerEvent) => {
      if (moveEvent.pointerId !== pointerId) return;
      const delta = startX - moveEvent.clientX;
      latest = Math.min(maxWidth, Math.max(MIN_TREE_WIDTH, startWidth + delta));
      if (!frame) frame = window.requestAnimationFrame(apply);
    };
    const finish = (upEvent?: PointerEvent) => {
      if (upEvent && upEvent.pointerId !== pointerId) return;
      window.removeEventListener("pointermove", onPointerMove);
      window.removeEventListener("pointerup", finish);
      window.removeEventListener("pointercancel", finish);
      if (frame) {
        window.cancelAnimationFrame(frame);
        frame = 0;
      }
      apply();
      document.body.style.cursor = "";
      document.body.style.userSelect = "";
      try {
        handle.releasePointerCapture(pointerId);
      } catch {
        // ignore if capture was already released
      }
      try {
        window.localStorage.setItem(TREE_WIDTH_KEY, String(latest));
      } catch {
        // storage may be unavailable
      }
    };

    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", finish);
    window.addEventListener("pointercancel", finish);
  };

  const dirty = activePath !== null && !fileError && draft !== savedContent;
  const lineCount = useMemo(() => draft.split("\n").length, [draft]);

  const loadDir = useCallback(async (path: string) => {
    setLoadingDirs((prev) => new Set(prev).add(path));
    try {
      const listing = await api.listWorkspaceDir(path || undefined, activeSessionId);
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
  }, [activeSessionId]);

  useEffect(() => {
    setDirs({});
    setExpanded(new Set());
    setLoadingDirs(new Set());
    setTreeError(null);
    setActivePath(null);
    setSelectedPath(null);
    setSavedContent("");
    setDraft("");
    setFileError(null);
    setSaveError(null);
    setSavedAt(null);
    setPending(null);
    setCreatingKind(null);
    setCreateMenuOpen(false);
    setNewPath("");
    setCreateError(null);
    setMenu(null);
    setRenamingPath(null);
    setDeleteTarget(null);
    setSearchQuery("");
    setSearchResults([]);
    setSearchError(null);
    if (hasWorkspace) void loadDir("");
  }, [workspaceKey, loadDir, hasWorkspace]);

  const refreshTree = useCallback(async () => {
    const paths = ["", ...Array.from(expanded)];
    await Promise.all(paths.map((path) => loadDir(path)));
  }, [expanded, loadDir]);

  useEffect(() => {
    const query = searchQuery.trim();
    if (!query) {
      setSearchResults([]);
      setSearchBusy(false);
      setSearchError(null);
      return;
    }
    let cancelled = false;
    setSearchBusy(true);
    const timer = window.setTimeout(async () => {
      try {
        const results = await api.searchWorkspaceFiles(
          query,
          undefined,
          undefined,
          activeSessionId,
        );
        if (cancelled) return;
        setSearchResults(results);
        setSearchError(null);
      } catch (error) {
        if (cancelled) return;
        setSearchError(errorMessage(error));
        setSearchResults([]);
      } finally {
        if (!cancelled) setSearchBusy(false);
      }
    }, 160);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [searchQuery, searchTick, workspaceKey, activeSessionId]);

  const toggleDir = (entry: WorkspaceEntry) => {
    const path = entry.path;
    setSelectedPath(path);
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
    setSelectedPath(path);
    setFileLoading(true);
    setFileError(null);
    setSaveError(null);
    setSavedAt(null);
    setSavedContent("");
    setDraft("");
    try {
      const file = await api.readWorkspaceFile(path, activeSessionId);
      if (openSeq.current !== seq) return;
      setSavedContent(file.content);
      setDraft(file.content);
    } catch (error) {
      if (openSeq.current !== seq) return;
      setFileError(errorMessage(error));
    } finally {
      if (openSeq.current === seq) setFileLoading(false);
    }
  }, [activeSessionId]);

  const openFile = (path: string) => {
    if (path === activePath) return;
    if (dirty) {
      setPending({ kind: "open", path });
      return;
    }
    void doOpenFile(path);
  };

  const openFileRef = useRef(openFile);
  openFileRef.current = openFile;

  useEffect(() => {
    if (!fileFocusRequest) return;
    clearFileFocusRequest();
    openFileRef.current(fileFocusRequest.path);
  }, [fileFocusRequest, clearFileFocusRequest]);

  useEffect(() => {
    if (!workspaceRevision) return;
    void refreshTree();
    if (activePath && !dirty && !fileLoading) {
      void doOpenFile(activePath);
    }
    // Refresh only when the workspace revision changes (e.g. agent revert).
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [workspaceRevision]);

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
      await api.writeWorkspaceFile(activePath, draft, activeSessionId);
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
  }, [activePath, activeSessionId, draft, fileError, refreshTree, savedContent, saving]);

  const requestCloseFile = () => {
    if (dirty) {
      setPending({ kind: "close" });
      return;
    }
    closeFile();
  };

  useImperativeHandle(ref, () => ({
    requestCloseTab() {
      if (dirty) setPending({ kind: "closeTab" });
      else closeTab("files");
    },
  }), [dirty, closeTab]);

  const continuePending = async (save: boolean) => {
    if (!pending) return;
    if (save && !(await handleSave())) return;
    if (pending.kind === "open") void doOpenFile(pending.path);
    else if (pending.kind === "closeTab") closeTab("files");
    else closeFile();
  };

  const openWith = async (mode: FileOpenMode) => {
    if (!activePath) return;
    try {
      await api.openWorkspaceFile(activePath, mode === "manager", activeSessionId);
    } catch (error) {
      setSaveError(errorMessage(error));
    }
  };

  const openEntryMenu = (entry: WorkspaceEntry, event: ReactMouseEvent) => {
    setSelectedPath(entry.path);
    setMenu({
      x: Math.min(event.clientX, window.innerWidth - 190),
      y: Math.min(event.clientY, window.innerHeight - 236),
      entry,
    });
  };

  const revealEntry = async (entry: WorkspaceEntry) => {
    setMenu(null);
    try {
      await api.openWorkspaceFile(entry.path, true, activeSessionId);
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  };

  const addEntryToChat = (entry: WorkspaceEntry) => {
    setMenu(null);
    insertComposer(`@${entry.path}`);
    showToast("已添加到对话", "info");
  };

  const copyEntryPath = async (entry: WorkspaceEntry, relative: boolean) => {
    setMenu(null);
    try {
      const text = relative
        ? entry.path
        : await api.workspaceFileAbsPath(entry.path, activeSessionId);
      const ok = await copyText(text);
      showToast(ok ? "已复制路径" : "复制失败", ok ? "info" : "error");
    } catch (error) {
      showToast(errorMessage(error), "error");
    }
  };

  const submitRename = async () => {
    if (!renamingPath || renameBusy) return;
    const previous = renamingPath;
    const slash = previous.lastIndexOf("/");
    const originalName = slash === -1 ? previous : previous.slice(slash + 1);
    const name = renameValue.trim();
    if (!name || name === originalName) {
      setRenamingPath(null);
      return;
    }
    setRenameBusy(true);
    try {
      const result = await api.renameWorkspaceFile(previous, name, activeSessionId);
      const nextPath = result.path;
      const remap = (value: string) =>
        value === previous
          ? nextPath
          : value.startsWith(`${previous}/`)
            ? `${nextPath}${value.slice(previous.length)}`
            : value;
      setRenamingPath(null);
      if (activePath) setActivePath(remap(activePath));
      if (selectedPath) setSelectedPath(remap(selectedPath));
      const nextExpanded = new Set(Array.from(expanded).map(remap));
      setExpanded(nextExpanded);
      await Promise.all(["", ...Array.from(nextExpanded)].map((path) => loadDir(path)));
      setSearchTick((value) => value + 1);
    } catch (error) {
      showToast(errorMessage(error), "error");
    } finally {
      setRenameBusy(false);
    }
  };

  const confirmDelete = async () => {
    if (!deleteTarget || deleteBusy) return;
    setDeleteBusy(true);
    try {
      const target = deleteTarget;
      await api.deleteWorkspaceFile(target.path, activeSessionId);
      setDeleteTarget(null);
      const underTarget = (value: string | null) =>
        value !== null && (value === target.path || value.startsWith(`${target.path}/`));
      if (underTarget(activePath)) closeFile();
      if (underTarget(selectedPath)) setSelectedPath(null);
      const nextExpanded = new Set(Array.from(expanded).filter((path) => !underTarget(path)));
      setExpanded(nextExpanded);
      setDirs((prev) => {
        const next = { ...prev };
        for (const key of Object.keys(next)) {
          if (underTarget(key)) delete next[key];
        }
        return next;
      });
      await Promise.all(["", ...Array.from(nextExpanded)].map((path) => loadDir(path)));
      setSearchTick((value) => value + 1);
      showToast("已删除", "info");
    } catch (error) {
      showToast(errorMessage(error), "error");
    } finally {
      setDeleteBusy(false);
    }
  };

  const submitCreate = async () => {
    if (!creatingKind || creatingBusy) return;
    const path = newPath.trim().replace(/^\/+/, "");
    if (!path) {
      setCreateError(creatingKind === "dir" ? "请填写文件夹名称" : "请填写文件名");
      return;
    }
    if (creatingKind === "file" && path.endsWith("/")) {
      setCreateError("请填写完整的文件名");
      return;
    }
    setCreatingBusy(true);
    setCreateError(null);
    try {
      if (creatingKind === "dir") {
        await api.createWorkspaceDir(path.replace(/\/+$/, ""), activeSessionId);
        setCreatingKind(null);
        setNewPath("");
        await refreshTree();
        return;
      }
      const result = await api.createWorkspaceFile(path, activeSessionId);
      setCreatingKind(null);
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
    if (!createMenuOpen) return;
    const onPointerDown = (event: MouseEvent) => {
      if (!createMenuRef.current?.contains(event.target as Node)) setCreateMenuOpen(false);
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setCreateMenuOpen(false);
    };
    document.addEventListener("mousedown", onPointerDown);
    document.addEventListener("keydown", onKeyDown);
    return () => {
      document.removeEventListener("mousedown", onPointerDown);
      document.removeEventListener("keydown", onKeyDown);
    };
  }, [createMenuOpen]);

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

  if (!activeWorkspace) {
    if (workspaces.length === 0) {
      return (
        <div className="flex h-full flex-col items-center justify-center gap-3 px-8 text-center">
          <span className="flex size-11 items-center justify-center rounded-2xl border border-line bg-surface text-muted">
            <FolderOpen className="size-5" strokeWidth={1.6} />
          </span>
          <div className="text-[12.5px] font-semibold text-ink-soft">还没有工作区</div>
          <button
            type="button"
            onClick={openWorkspaceDialog}
            className="rounded-xl border border-line bg-surface px-3 py-1.5 text-[12px] font-medium text-ink-soft transition hover:bg-canvas"
          >
            新建工作区
          </button>
        </div>
      );
    }
    return (
      <div className="flex h-full flex-col items-center justify-center gap-3 px-8 text-center">
        <span className="flex size-11 items-center justify-center rounded-2xl border border-line bg-surface text-muted">
          <FolderOpen className="size-5" strokeWidth={1.6} />
        </span>
        <div className="text-[12.5px] font-semibold text-ink-soft">未选择工作区</div>
        {activeSessionId === null && !windowWorkspaceId && (
          <WorkspaceMenu
            workspace={null}
            workspaces={workspaces}
            selectable
            onSelect={setDraftWorkspace}
            onCreate={openWorkspaceDialog}
          />
        )}
      </div>
    );
  }

  const treeMenu = (
    <div ref={createMenuRef} className="relative">
      <button
        type="button"
        aria-haspopup="menu"
        aria-expanded={createMenuOpen}
        onClick={() => setCreateMenuOpen((value) => !value)}
        title="文件操作"
        aria-label="文件操作"
        className={cn(
          "flex size-7 items-center justify-center rounded-lg transition",
          createMenuOpen ? "bg-canvas text-ink" : "text-muted hover:bg-canvas hover:text-ink",
        )}
      >
        <Ellipsis className="size-4" />
      </button>
      {createMenuOpen && (
        <div
          role="menu"
          className="absolute right-0 top-full z-40 mt-1 w-[132px] rounded-xl border border-line bg-surface p-1.5 text-[12.5px] text-ink-soft shadow-[0_18px_45px_-24px_rgba(15,23,42,0.55)]"
        >
          {(["file", "dir"] as const).map((kind) => (
            <button
              key={kind}
              type="button"
              role="menuitem"
              onClick={() => {
                setCreateMenuOpen(false);
                setCreatingKind(kind);
                setNewPath("");
                setCreateError(null);
              }}
              className="flex w-full items-center rounded-lg px-2.5 py-1.5 hover:bg-canvas"
            >
              {kind === "file" ? "新建文件" : "新建文件夹"}
            </button>
          ))}
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              setCreateMenuOpen(false);
              void refreshTree();
              setSearchTick((value) => value + 1);
            }}
            className="flex w-full items-center rounded-lg px-2.5 py-1.5 hover:bg-canvas"
          >
            刷新文件列表
          </button>
        </div>
      )}
    </div>
  );

  const treePane = (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="shrink-0 px-1.5 pt-1.5">
        <input
          value={searchQuery}
          onChange={(event) => setSearchQuery(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Escape") {
              event.preventDefault();
              event.stopPropagation();
              setSearchQuery("");
            }
          }}
          placeholder="筛选文件…"
          spellCheck={false}
          autoCapitalize="off"
          aria-label="搜索文件"
          className="h-7 w-full rounded-lg border border-line bg-surface px-2.5 text-[12px] text-ink outline-none transition placeholder:text-faint focus:border-brand/45"
        />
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
                setCreatingKind(null);
                setCreateError(null);
              }
            }}
            onBlur={() => {
              if (creatingBusy) return;
              setCreatingKind(null);
              setCreateError(null);
            }}
            placeholder={
              creatingKind === "dir"
                ? multiFolder
                  ? "文件夹标签/reports"
                  : "如 reports"
                : multiFolder
                  ? "文件夹标签/reports/notes.md"
                  : "如 reports/notes.md"
            }
            spellCheck={false}
            autoCapitalize="off"
            aria-label={creatingKind === "dir" ? "新文件夹路径" : "新文件路径"}
            disabled={creatingBusy}
            className="w-full rounded-lg border border-line-strong/70 bg-surface px-2.5 py-1.5 font-mono text-[11.5px] text-ink outline-none transition placeholder:text-faint focus:border-brand/45 disabled:opacity-60"
          />
          {createError && (
            <p className="mt-1 break-words text-[11px] leading-4 text-danger">{createError}</p>
          )}
        </div>
      )}

      <div className="scroll-thin min-h-0 flex-1 overflow-y-auto px-2 pb-2 pt-1.5">
        {searchQuery.trim() ? (
          searchBusy && searchResults.length === 0 ? (
            <div className="flex items-center justify-center gap-1.5 py-8 text-[12px] text-faint">
              <Loader2 className="size-3.5 animate-spin" />
              搜索中…
            </div>
          ) : searchError ? (
            <div className="mx-1 mt-1 rounded-xl bg-danger-soft px-3 py-2.5 text-[11.5px] leading-[1.6] text-danger">
              {searchError}
            </div>
          ) : searchResults.length === 0 ? (
            <div className="px-3 py-8 text-center text-[12px] text-muted">未找到匹配文件</div>
          ) : (
            <div>
              {searchResults.map((entry) => {
                const Icon = entryIcon(entry.name);
                const active = activePath === entry.path;
                if (renamingPath === entry.path) {
                  return (
                    <div
                      key={entry.path}
                      className="flex w-full items-center gap-1.5 rounded-lg bg-canvas px-2 py-1 text-[12.5px] text-ink-soft"
                    >
                      <Icon className="size-3.5 shrink-0 text-muted" strokeWidth={1.8} />
                      <input
                        autoFocus
                        value={renameValue}
                        onChange={(event) => setRenameValue(event.target.value)}
                        onFocus={(event) => {
                          const dot = event.currentTarget.value.lastIndexOf(".");
                          if (dot > 0) event.currentTarget.setSelectionRange(0, dot);
                          else event.currentTarget.select();
                        }}
                        onKeyDown={(event) => {
                          if (event.key === "Enter") {
                            event.preventDefault();
                            event.currentTarget.blur();
                          } else if (event.key === "Escape") {
                            event.preventDefault();
                            event.stopPropagation();
                            setRenamingPath(null);
                          }
                        }}
                        onBlur={() => void submitRename()}
                        onContextMenu={(event) => event.stopPropagation()}
                        spellCheck={false}
                        aria-label="新文件名"
                        className="min-w-0 flex-1 rounded-md border border-brand/45 bg-surface px-1.5 py-0.5 font-sans text-[12px] font-normal text-ink outline-none ring-2 ring-brand/10"
                      />
                    </div>
                  );
                }
                const slash = entry.path.lastIndexOf("/");
                const dir = slash > 0 ? entry.path.slice(0, slash) : "";
                return (
                  <button
                    key={entry.path}
                    type="button"
                    onClick={() => openFile(entry.path)}
                    onContextMenu={(event) => {
                      event.preventDefault();
                      openEntryMenu(entry, event);
                    }}
                    title={entry.path}
                    className={cn(
                      "flex w-full items-center gap-1.5 rounded-lg py-1 pl-2 pr-2 text-left text-[12.5px] transition",
                      active
                        ? "bg-brand-soft font-semibold text-brand"
                        : "text-ink-soft hover:bg-canvas",
                    )}
                  >
                    <Icon
                      className={cn("size-3.5 shrink-0", active ? "text-brand" : "text-muted")}
                      strokeWidth={1.8}
                    />
                    <span className="min-w-0 flex-1 truncate">{entry.name}</span>
                    {dir && (
                      <span className="max-w-[45%] shrink-0 truncate text-[10px] text-faint">
                        {dir}
                      </span>
                    )}
                  </button>
                );
              })}
            </div>
          )
        ) : treeError ? (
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
              onClick={() => {
                setCreatingKind("file");
                setNewPath("");
                setCreateError(null);
              }}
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
            selectedPath={selectedPath}
            compact
            onToggle={toggleDir}
            onOpen={openFile}
            onContextMenu={openEntryMenu}
            renamingPath={renamingPath}
            renameValue={renameValue}
            onRenameChange={setRenameValue}
            onRenameCommit={() => void submitRename()}
            onRenameCancel={() => setRenamingPath(null)}
          />
        )}
      </div>
    </div>
  );

  return (
    <div className="flex h-full min-h-0 flex-col bg-surface">
      <div className="flex h-10 shrink-0 items-center justify-between gap-2 border-b border-line/80 px-2.5">
        <div className="flex min-w-0 items-center gap-1.5">
          {activePath ? (
            <>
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
            </>
          ) : (
            <>
              <span title={workspace || rootName} className="truncate font-mono text-[13px] text-muted">{rootName}</span>
              {worktreeBranch && (
                <span
                  title={activeSession?.worktreePath ?? undefined}
                  className="inline-flex shrink-0 items-center gap-1 rounded-md bg-brand-soft px-1.5 py-0.5 text-[10px] font-medium text-brand"
                >
                  <GitFork className="size-3 shrink-0" strokeWidth={1.8} />
                  <span className="max-w-[120px] truncate">{worktreeBranch}</span>
                </span>
              )}
            </>
          )}
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {activePath && (
            <>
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
              <FileOpenMenu onOpen={(mode) => void openWith(mode)} />
            </>
          )}
          <button
            type="button"
            onClick={toggleTree}
            title={treeCollapsed ? "展开目录树" : "收起目录树"}
            aria-label={treeCollapsed ? "展开目录树" : "收起目录树"}
            aria-pressed={!treeCollapsed}
            className={cn(
              "flex size-7 items-center justify-center rounded-lg border transition",
              treeCollapsed
                ? "border-line bg-surface text-muted hover:bg-canvas hover:text-ink"
                : "border-line bg-canvas text-ink hover:bg-rail",
            )}
          >
            <ListTree className="size-3.5" strokeWidth={1.9} />
          </button>
          {!treeCollapsed && treeMenu}
        </div>
      </div>

          {pending && (
            <div className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-amber/25 bg-amber-soft px-2.5 py-2 text-[11.5px] text-amber">
              <span>
                {pending.kind !== "open" ? "有未保存的修改，确定关闭？" : "有未保存的修改，保存后再切换？"}
              </span>
              <div className="flex items-center gap-1">
                <button
                  type="button"
                  onClick={() => void continuePending(true)}
                  disabled={saving}
                  className="rounded-lg bg-brand px-2 py-0.5 text-[11px] font-semibold text-white transition hover:bg-brand-strong disabled:opacity-60"
                >
                  {pending.kind !== "open" ? "保存并关闭" : "保存并打开"}
                </button>
                <button
                  type="button"
                  onClick={() => void continuePending(false)}
                  className="rounded-lg px-2 py-0.5 text-[11px] font-medium text-amber transition hover:bg-surface/60"
                >
                  {pending.kind !== "open" ? "放弃并关闭" : "放弃修改"}
                </button>
                <button
                  type="button"
                  onClick={() => setPending(null)}
                  className="rounded-lg px-2 py-0.5 text-[11px] font-medium text-muted transition hover:bg-surface/60"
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
                className="shrink-0 rounded-md p-1 transition hover:bg-surface/50"
              >
                <X className="size-3.5" />
              </button>
            </div>
          )}

      <div ref={bodyRef} className="flex min-h-0 flex-1">
        <section className="flex min-w-0 flex-1 flex-col bg-surface">
          {!activePath ? (
            <div className="flex min-h-0 flex-1 flex-col items-center justify-center gap-2 px-3 text-center">
              <FileText className="size-8 text-faint" strokeWidth={1.4} />
              <div className="text-[13px] font-medium text-muted">选择一个文件</div>
            </div>
          ) : (
            <>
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
                  onClick={() => void openWith("default")}
                  className="inline-flex items-center gap-1.5 rounded-xl border border-line-strong/70 bg-surface px-3 py-1.5 text-[11.5px] font-medium text-ink-soft transition hover:border-brand/35 hover:text-ink"
                >
                  <ExternalLink className="size-3.5" strokeWidth={1.8} />
                  用系统程序打开
                </button>
              </div>
            ) : (
              <div className="flex min-h-0 min-w-0 flex-1 flex-col">
                <Suspense
                  fallback={
                    <div className="flex flex-1 items-center justify-center gap-2 text-[12px] text-muted">
                      <Loader2 className="size-4 animate-spin" />
                      正在加载编辑器…
                    </div>
                  }
                >
                  <CodeEditor
                    key={activePath}
                    path={activePath}
                    value={draft}
                    ariaLabel={`编辑 ${activePath}`}
                    onChange={(next) => {
                      setDraft(next);
                      if (saveError) setSaveError(null);
                    }}
                  />
                </Suspense>
              </div>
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
            </>
          )}
        </section>
        {!treeCollapsed && (
          <>
            <div
              role="separator"
              aria-orientation="vertical"
              aria-label="调整目录树宽度"
              onPointerDown={beginTreeResize}
              className="group relative z-10 -mx-[4px] w-2 shrink-0 cursor-col-resize touch-none select-none"
            >
              <div className="pointer-events-none absolute inset-y-0 left-1/2 w-px -translate-x-1/2 bg-line/80 transition-colors group-hover:bg-brand/40 group-active:bg-brand/60" />
            </div>
            <aside
              style={{ width: treeWidth }}
              className="flex max-w-[calc(100%-180px)] shrink-0 flex-col bg-surface"
            >
              {treePane}
            </aside>
          </>
        )}
      </div>

      {menu && (
        <div
          role="menu"
          style={{ left: menu.x, top: menu.y }}
          onMouseDown={(event) => event.stopPropagation()}
          className="fixed z-50 w-[168px] rounded-xl border border-line bg-surface p-1.5 shadow-[0_22px_60px_-24px_rgba(15,23,42,0.55)]"
        >
          <button
            type="button"
            role="menuitem"
            onClick={() => void revealEntry(menu.entry)}
            className="flex w-full items-center rounded-lg px-2.5 py-1.5 text-left text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas hover:text-ink"
          >
            在 Finder 中显示
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => addEntryToChat(menu.entry)}
            className="flex w-full items-center rounded-lg px-2.5 py-1.5 text-left text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas hover:text-ink"
          >
            添加到对话
          </button>
          {menu.entry.kind !== "dir" && (
            <button
              type="button"
              role="menuitem"
              onClick={() => {
                setMenu(null);
                openFile(menu.entry.path);
              }}
              className="flex w-full items-center rounded-lg px-2.5 py-1.5 text-left text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas hover:text-ink"
            >
              在新标签页中打开
            </button>
          )}
          <div className="my-1 h-px bg-line/70" />
          <button
            type="button"
            role="menuitem"
            onClick={() => void copyEntryPath(menu.entry, false)}
            className="flex w-full items-center rounded-lg px-2.5 py-1.5 text-left text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas hover:text-ink"
          >
            复制路径
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => void copyEntryPath(menu.entry, true)}
            className="flex w-full items-center rounded-lg px-2.5 py-1.5 text-left text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas hover:text-ink"
          >
            复制相对路径
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              const entry = menu.entry;
              setMenu(null);
              setRenamingPath(entry.path);
              setRenameValue(entry.name);
            }}
            className="flex w-full items-center rounded-lg px-2.5 py-1.5 text-left text-[12.5px] font-medium text-ink-soft transition hover:bg-canvas hover:text-ink"
          >
            重命名
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              const entry = menu.entry;
              setMenu(null);
              setDeleteTarget(entry);
            }}
            className="flex w-full items-center rounded-lg px-2.5 py-1.5 text-left text-[12.5px] font-medium text-danger transition hover:bg-danger-soft"
          >
            删除
          </button>
        </div>
      )}

      {deleteTarget && (
        <Modal
          onClose={() => {
            if (!deleteBusy) setDeleteTarget(null);
          }}
          className="max-w-[380px]"
        >
          <div className="rounded-2xl border border-line bg-surface p-4 shadow-[0_24px_70px_-28px_rgba(15,23,42,0.6)]">
            <div className="text-[13px] font-semibold text-ink">
              {deleteTarget.kind === "dir" ? "删除文件夹？" : "删除文件？"}
            </div>
            <p className="mt-2 break-all rounded-lg bg-canvas px-2.5 py-2 font-mono text-[11.5px] leading-[1.6] text-muted">
              {deleteTarget.path}
            </p>
            {deleteTarget.kind === "dir" && (
              <p className="mt-2 text-[11.5px] leading-4 text-muted">其中的所有内容将一并删除</p>
            )}
            <div className="mt-4 flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setDeleteTarget(null)}
                disabled={deleteBusy}
                className="rounded-lg px-3 py-1.5 text-[12px] font-medium text-muted transition hover:bg-canvas hover:text-ink disabled:opacity-60"
              >
                取消
              </button>
              <button
                type="button"
                onClick={() => void confirmDelete()}
                disabled={deleteBusy}
                className="rounded-lg bg-danger px-3 py-1.5 text-[12px] font-semibold text-white transition hover:opacity-90 disabled:opacity-60"
              >
                {deleteBusy ? "删除中…" : "删除"}
              </button>
            </div>
          </div>
        </Modal>
      )}
    </div>
  );
}
