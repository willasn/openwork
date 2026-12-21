import ReactDOM from "react-dom/client";
import App from "./App";
import "./index.css";

async function bootstrap() {
  if (import.meta.env.DEV && import.meta.env.VITE_TAURI_MOCK === "1") {
    const { installTauriMock } = await import("./lib/tauriMock");
    installTauriMock();
  }
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(<App />);
}

void bootstrap();
