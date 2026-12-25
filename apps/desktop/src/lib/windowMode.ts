import { getCurrentWindow } from "@tauri-apps/api/window";

export const WORKSPACE_WINDOW_PREFIX = "workspace-";

export type WindowMode =
  | { kind: "main" }
  | { kind: "workspace"; workspaceId: string };

export function getWindowMode(): WindowMode {
  if (typeof window !== "undefined" && "__TAURI_INTERNALS__" in window) {
    try {
      const label = getCurrentWindow().label;
      if (label.startsWith(WORKSPACE_WINDOW_PREFIX)) {
        return { kind: "workspace", workspaceId: label.slice(WORKSPACE_WINDOW_PREFIX.length) };
      }
    } catch {
      // Fall back to the main layout when the window label is unavailable.
    }
  }
  return { kind: "main" };
}
