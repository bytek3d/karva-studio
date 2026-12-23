import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { logUi } from "./lib/api";
import "./index.css";

// yakalanmamış arayüz hataları günlük dosyasına yazılır
window.addEventListener("error", (e) => void logUi(`${e.message} (${e.filename}:${e.lineno})`).catch(() => {}));
window.addEventListener("unhandledrejection", (e) => void logUi(String(e.reason?.stack ?? e.reason)).catch(() => {}));

// WebView'in kendi menüsü ve kısayolları (Geri, Yenile, Yazdır…) uygulamada anlamsız; yenileme açık modeli kapatırdı
const typing = (e: Event) => e.target instanceof HTMLElement && !!e.target.closest("input, textarea, [contenteditable]");
window.addEventListener("contextmenu", (e) => typing(e) || e.preventDefault());
if (import.meta.env.PROD) {
  window.addEventListener("keydown", (e) => {
    const key = e.key.toLowerCase();
    if (key === "f5" || ((e.ctrlKey || e.metaKey) && (key === "r" || key === "p"))) e.preventDefault();
  });
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>
);
