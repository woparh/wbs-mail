import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Icon, LogoMark, Wordmark } from "../icons";
import { DEFAULT_LOGO, type LogoVariant } from "../logo";
import { isAndroid } from "../platform";

interface TitleBarProps {
  subtitle: string;
  logo?: LogoVariant;
}

/** Frameless title bar in the WBS Kit hub style: brand, subtitle, drag region and window controls. */
export function TitleBar({ subtitle, logo = DEFAULT_LOGO }: TitleBarProps) {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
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
      /* plain browser preview */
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

  if (isAndroid) return null;

  return (
    <header
      className="titlebar"
      data-tauri-drag-region
      onDoubleClick={(event) => {
        if ((event.target as HTMLElement).closest("button")) return;
        toggleMaximize();
      }}
    >
      <div className="tb-title" data-tauri-drag-region>
        <span className="logo brand">
          <LogoMark size={24} variant={logo} />
        </span>
        <span data-tauri-drag-region>
          <Wordmark />
        </span>
        <span className="tb-sub">· {subtitle}</span>
      </div>
      <div className="spacer" data-tauri-drag-region />
      <button
        type="button"
        className="tb-btn"
        aria-label="Свернуть окно"
        title="Свернуть"
        onClick={minimize}
      >
        <Icon name="minimize" size={15} strokeWidth={1.6} />
      </button>
      <button
        type="button"
        className="tb-btn"
        aria-label={maximized ? "Восстановить окно" : "Развернуть окно"}
        title={maximized ? "Восстановить" : "Развернуть"}
        onClick={toggleMaximize}
      >
        <Icon name={maximized ? "restore" : "maximize"} size={14} strokeWidth={1.6} />
      </button>
      <button
        type="button"
        className="tb-btn close"
        aria-label="Закрыть окно"
        title="Закрыть"
        onClick={close}
      >
        <Icon name="close" size={15} strokeWidth={1.6} />
      </button>
      {maximized && <span className="sr-only">Окно развёрнуто</span>}
    </header>
  );
}
