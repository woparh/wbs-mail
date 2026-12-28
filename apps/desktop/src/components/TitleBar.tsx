import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Icon, LogoMark, Wordmark } from "../icons";
import { isAndroid } from "../platform";

interface TitleBarProps {
  subtitle: string;
}

/** Frameless-window title bar: drag region, brand and native window controls. */
export function TitleBar({ subtitle }: TitleBarProps) {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    // Android has no desktop window controls; the system handles the window lifecycle.
    if (isAndroid) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    try {
      const win = getCurrentWindow();
      win
        .isMaximized()
        .then((value) => {
          if (!disposed) setMaximized(value);
        })
        .catch(() => {});
      win
        .onResized(() => {
          win
            .isMaximized()
            .then((value) => {
              if (!disposed) setMaximized(value);
            })
            .catch(() => {});
        })
        .then((fn) => {
          if (disposed) fn();
          else unlisten = fn;
        })
        .catch(() => {});
    } catch {
      // Running outside Tauri (plain browser preview): the bar stays passive.
    }
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const minimize = () => {
    try {
      void getCurrentWindow().minimize();
    } catch {
      /* preview */
    }
  };
  const toggleMaximize = () => {
    try {
      void getCurrentWindow().toggleMaximize();
    } catch {
      /* preview */
    }
  };
  const close = () => {
    try {
      void getCurrentWindow().close();
    } catch {
      /* preview */
    }
  };

  // Android is full-screen: system panels are hidden and the app draws its own shell.
  if (isAndroid) return null;

  return (
    <header
      className="titlebar"
      data-tauri-drag-region={isAndroid ? undefined : true}
      onDoubleClick={
        isAndroid
          ? undefined
          : (event) => {
              if ((event.target as HTMLElement).closest(".titlebar-controls")) return;
              toggleMaximize();
            }
      }
    >
      <div className="titlebar-brand" data-tauri-drag-region={isAndroid ? undefined : true}>
        <LogoMark size={22} />
        <span className="titlebar-name" data-tauri-drag-region={isAndroid ? undefined : true}>
          <Wordmark />
        </span>
        <span className="titlebar-sub" data-tauri-drag-region={isAndroid ? undefined : true}>
          {subtitle}
        </span>
      </div>
      {!isAndroid && <div className="titlebar-drag" data-tauri-drag-region />}
      {!isAndroid && (
        <div className="titlebar-controls">
          <button
            type="button"
            className="win-btn"
            aria-label="Свернуть окно"
            title="Свернуть"
            onClick={minimize}
          >
            <Icon name="minimize" size={15} strokeWidth={1.6} />
          </button>
          <button
            type="button"
            className="win-btn"
            aria-label={maximized ? "Восстановить окно" : "Развернуть окно"}
            title={maximized ? "Восстановить" : "Развернуть"}
            onClick={toggleMaximize}
          >
            <Icon name={maximized ? "restore" : "maximize"} size={14} strokeWidth={1.6} />
          </button>
          <button
            type="button"
            className="win-btn win-btn-close"
            aria-label="Закрыть окно"
            title="Закрыть"
            onClick={close}
          >
            <Icon name="close" size={16} strokeWidth={1.6} />
          </button>
        </div>
      )}
    </header>
  );
}
