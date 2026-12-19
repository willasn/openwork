import { useEffect } from "react";
import { AlertTriangle, Loader2, RefreshCw } from "lucide-react";
import { api } from "./lib/api";
import { useAppStore } from "./store/useAppStore";
import { ApprovalDialog } from "./components/ApprovalDialog";
import { ChatView } from "./components/ChatView";
import { Inspector } from "./components/Inspector";
import { LogoMark } from "./components/Brand";
import { SettingsDialog } from "./components/SettingsDialog";
import { Sidebar } from "./components/Sidebar";
import { Toast } from "./components/Toast";

function BootScreen() {
  return (
    <div className="flex h-screen w-screen flex-col items-center justify-center gap-4 bg-canvas">
      <LogoMark size={44} />
      <div className="text-center">
        <div className="text-[15px] font-semibold tracking-[-0.01em] text-ink">OpenWork</div>
        <div className="mt-1.5 flex items-center justify-center gap-2 text-[12px] text-muted">
          <Loader2 className="size-3.5 animate-spin" strokeWidth={2} />
          正在准备本地工作台…
        </div>
      </div>
    </div>
  );
}

function BootError({ message }: { message: string }) {
  return (
    <div className="flex h-screen w-screen items-center justify-center bg-canvas px-8">
      <div className="w-full max-w-[460px] rounded-2xl border border-line bg-surface p-6 shadow-[0_24px_60px_-40px_rgba(20,18,14,0.55)]">
        <div className="flex items-center gap-2.5">
          <span className="flex size-9 items-center justify-center rounded-xl bg-danger-soft text-danger">
            <AlertTriangle className="size-4.5" strokeWidth={1.9} />
          </span>
          <div>
            <div className="text-[14px] font-semibold text-ink">工作台启动失败</div>
            <div className="text-[11.5px] text-muted">本地服务初始化时遇到了问题</div>
          </div>
        </div>
        <p className="mt-4 whitespace-pre-wrap break-words rounded-xl bg-canvas px-3.5 py-3 font-mono text-[11.5px] leading-[1.7] text-ink-soft">
          {message}
        </p>
        <button
          type="button"
          onClick={() => {
            useAppStore.setState({ ready: false, initError: null });
            void useAppStore.getState().init();
          }}
          className="mt-4 inline-flex items-center gap-2 rounded-xl bg-brand px-4 py-2 text-[12.5px] font-semibold text-white transition hover:bg-brand-strong"
        >
          <RefreshCw className="size-3.5" strokeWidth={2} />
          重试
        </button>
      </div>
    </div>
  );
}

export default function App() {
  const ready = useAppStore((state) => state.ready);
  const initError = useAppStore((state) => state.initError);
  const settingsOpen = useAppStore((state) => state.settingsOpen);
  const inspectorOpen = useAppStore((state) => state.inspectorOpen);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    api
      .listenAgentEvents((event) => useAppStore.getState().handleEvent(event))
      .then((stop) => {
        if (disposed) stop();
        else unlisten = stop;
      })
      .catch((error) => {
        console.error("failed to subscribe to agent events", error);
      });
    void useAppStore.getState().init();
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const modifier = event.metaKey || event.ctrlKey;
      if (!modifier) return;
      if (event.key.toLowerCase() === "n") {
        event.preventDefault();
        useAppStore.getState().startDraft();
      } else if (event.key === ",") {
        event.preventDefault();
        useAppStore.getState().openSettings();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  if (!ready) return <BootScreen />;
  if (initError) return <BootError message={initError} />;

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-canvas text-ink">
      <Sidebar />
      <ChatView />
      {inspectorOpen && <Inspector />}
      {settingsOpen && <SettingsDialog />}
      <ApprovalDialog />
      <Toast />
    </div>
  );
}
