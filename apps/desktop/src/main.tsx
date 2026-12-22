import ReactDOM from "react-dom/client";
import App from "./App";
import { applyTheme, getStoredTheme } from "./lib/theme";
import "./index.css";

applyTheme(getStoredTheme());

async function bootstrap() {
  if (import.meta.env.DEV && import.meta.env.VITE_TAURI_MOCK === "1") {
    const { installTauriMock } = await import("./lib/tauriMock");
    installTauriMock();
  }
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(<App />);
}

document.addEventListener("contextmenu", (event) => {
  const target = event.target as HTMLElement | null;
  if (target?.closest("input, textarea, [contenteditable='true']")) return;
  event.preventDefault();
});

void bootstrap();
