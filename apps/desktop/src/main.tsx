import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { isAndroid, syncAndroidSystemBars } from "./platform";
import "./styles.css";

// Lets CSS adapt the shell before the first paint (safe areas, no desktop window chrome,
// native acrylic backdrop on Windows). Android keeps the opaque in-app aurora.
const userAgent = typeof navigator !== "undefined" ? navigator.userAgent : "";
document.documentElement.dataset.platform = isAndroid
  ? "android"
  : /Windows/i.test(userAgent)
    ? "windows"
    : "desktop";
if (isAndroid) {
  let storedTheme = "dark";
  try {
    storedTheme = window.localStorage.getItem("wbs-mail-theme") ?? "dark";
  } catch {
    /* storage unavailable: dark is the default */
  }
  syncAndroidSystemBars(storedTheme !== "light");
}

const container = document.getElementById("root");
if (container) {
  createRoot(container).render(
    <StrictMode>
      <App />
    </StrictMode>,
  );
}
