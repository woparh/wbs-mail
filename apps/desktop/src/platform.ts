import { invoke } from "@tauri-apps/api/core";

/** Runtime platform helpers shared by the webview UI. */
export const isAndroid: boolean =
  typeof navigator !== "undefined" && /Android/i.test(navigator.userAgent);

/** Where mailbox secrets are kept: Windows Credential Manager or Android Keystore. */
export const secretStoreLabel = isAndroid ? "Android Keystore" : "Windows Credential Manager";
export const secretStoreTitle = isAndroid
  ? "Android Keystore"
  : "Windows Credential Manager («Диспетчер учётных данных»)";

export type NotificationPermissionState = "granted" | "prompt" | "denied";

/** Payload of one branded "new mail" notification rendered by MainActivity. */
export interface MailNotificationPayload {
  message_id: number;
  mailbox_id: string;
  sender: string;
  sender_email: string;
  subject: string;
  snippet: string;
  mailbox: string;
  address: string;
  has_attachments: boolean;
}

export interface NotificationTap {
  message_id: number;
  mailbox_id: string;
}

export interface PickedFile {
  name: string;
  mime: string;
  size: number;
  dataBase64: string;
}

export interface PickedFilesResult {
  items: PickedFile[];
  errors: string[];
}

interface AndroidBridge {
  /** Native side switches status/navigation bar icons: light icons for the dark theme. */
  setDark(dark: boolean): void;
  notificationPermission?(): string;
  requestNotificationPermission?(): void;
  openNotificationSettings?(): void;
  postMailNotification?(payload: string): void;
  /** Returns and clears the pending tap payload (cold start deep link), or null. */
  consumePendingNotificationTap?(): string | null;
  /** Opens the system document picker (multiple files) for compose attachments. */
  pickFiles?(): void;
  /** Opens an http(s) page (a link from a letter, GitHub / WBS / OAuth help) in the system browser. */
  openUrl?(url: string): void;
}

function androidBridge(): AndroidBridge | undefined {
  return (window as unknown as { WBSAndroid?: AndroidBridge }).WBSAndroid;
}

/** GitHub repository and releases links used by the app (open-source code and updates). */
export const GITHUB_REPO_URL = "https://github.com/woparh/wbs-mail";
export const GITHUB_RELEASES_URL = "https://github.com/woparh/wbs-mail/releases/latest";
export const GITHUB_RELEASES_ALL_URL = "https://github.com/woparh/wbs-mail/releases";

/** Public star count for the star banner; failures stay silent and show «…». */
export async function fetchGithubStars(): Promise<number | null> {
  try {
    const response = await fetch("https://api.github.com/repos/woparh/wbs-mail", {
      headers: { Accept: "application/vnd.github+json" },
    });
    if (!response.ok) return null;
    const body = (await response.json()) as { stargazers_count?: unknown };
    return typeof body.stargazers_count === "number" ? body.stargazers_count : null;
  } catch {
    return null;
  }
}

/** Opens an external http(s) page in the system browser (native bridge on Android, Rust command on desktop). */
export async function openExternalUrl(url: string): Promise<void> {
  if (isAndroid) {
    const bridge = androidBridge();
    if (!bridge?.openUrl) throw new Error("Браузер на этой платформе недоступен.");
    bridge.openUrl(url);
    return;
  }
  await invoke("open_external_link", { url });
}

/** Keeps Android system-bar icons readable when the in-app theme changes. */
export function syncAndroidSystemBars(dark: boolean): void {
  try {
    androidBridge()?.setDark(dark);
  } catch {
    /* browser preview or non-Android shell */
  }
}

interface AndroidKeyboardHost {
  __wbsKeyboardInset?: (cssPixels: number) => void;
}

/**
 * Native IME insets in CSS pixels. The keyboard overlays the edge-to-edge WebView,
 * and WebView's visualViewport does not shrink for it, so MainActivity reports the inset.
 */
export function onAndroidKeyboardInset(handler: (cssPixels: number) => void): () => void {
  const host = window as unknown as AndroidKeyboardHost;
  host.__wbsKeyboardInset = handler;
  return () => {
    if (host.__wbsKeyboardInset === handler) delete host.__wbsKeyboardInset;
  };
}

/** Current state of the Android notification permission ("prompt" means the dialog was never shown). */
export function androidNotificationPermission(): NotificationPermissionState {
  try {
    const value = androidBridge()?.notificationPermission?.();
    if (value === "granted" || value === "denied" || value === "prompt") return value;
  } catch {
    /* bridge unavailable */
  }
  return "denied";
}

/** Shows the Android 13+ runtime permission dialog (result arrives via onAndroidNotificationPermission). */
export function requestAndroidNotificationPermission(): void {
  try {
    androidBridge()?.requestNotificationPermission?.();
  } catch {
    /* bridge unavailable */
  }
}

/** Opens the system notification settings of WBS Mail (used after a permanent denial). */
export function openAndroidNotificationSettings(): void {
  try {
    androidBridge()?.openNotificationSettings?.();
  } catch {
    /* bridge unavailable */
  }
}

/** Opens the Android system document picker; the result arrives via onAndroidFilesPicked. */
export function pickAndroidFiles(): boolean {
  try {
    const bridge = androidBridge();
    if (!bridge?.pickFiles) return false;
    bridge.pickFiles();
    return true;
  } catch {
    return false;
  }
}

interface AndroidNotificationHost {
  __wbsNotificationPermission?: (granted: boolean) => void;
  __wbsNotificationTap?: (rawPayload: string) => void;
  __wbsFilesPicked?: (rawPayload: string) => void;
}

/** Receives files chosen in the Android document picker. */
export function onAndroidFilesPicked(handler: (result: PickedFilesResult) => void): () => void {
  const host = window as unknown as AndroidNotificationHost;
  host.__wbsFilesPicked = (rawPayload: string) => {
    try {
      const value = JSON.parse(rawPayload) as Partial<PickedFilesResult>;
      const items = Array.isArray(value.items)
        ? value.items
            .filter(
              (item): item is PickedFile =>
                !!item &&
                typeof item.name === "string" &&
                typeof item.dataBase64 === "string",
            )
            .map((item) => ({
              name: item.name,
              mime: typeof item.mime === "string" && item.mime ? item.mime : "application/octet-stream",
              size: typeof item.size === "number" ? item.size : 0,
              dataBase64: item.dataBase64,
            }))
        : [];
      const errors = Array.isArray(value.errors)
        ? value.errors.filter((item): item is string => typeof item === "string")
        : [];
      handler({ items, errors });
    } catch {
      handler({ items: [], errors: ["Не удалось прочитать выбранные файлы"] });
    }
  };
  return () => {
    if (host.__wbsFilesPicked) delete host.__wbsFilesPicked;
  };
}

/** Receives the result of the runtime permission dialog. */
export function onAndroidNotificationPermission(
  handler: (granted: boolean) => void,
): () => void {
  const host = window as unknown as AndroidNotificationHost;
  host.__wbsNotificationPermission = handler;
  return () => {
    if (host.__wbsNotificationPermission === handler) delete host.__wbsNotificationPermission;
  };
}

/** Posts one branded notification through the native Android notification channel. */
export function postAndroidMailNotification(payload: MailNotificationPayload): boolean {
  try {
    const bridge = androidBridge();
    if (!bridge?.postMailNotification) return false;
    bridge.postMailNotification(JSON.stringify(payload));
    return true;
  } catch {
    return false;
  }
}

/**
 * Subscribes to taps on WBS Mail notifications: both a live tap (native calls
 * window.__wbsNotificationTap) and a cold-start deep link consumed on registration.
 */
export function onAndroidNotificationTap(handler: (tap: NotificationTap) => void): () => void {
  const host = window as unknown as AndroidNotificationHost;

  const parse = (raw: unknown): NotificationTap | null => {
    try {
      const value = typeof raw === "string" ? JSON.parse(raw) : raw;
      if (
        value &&
        typeof value === "object" &&
        typeof (value as NotificationTap).message_id === "number" &&
        (value as NotificationTap).message_id > 0
      ) {
        return {
          message_id: (value as NotificationTap).message_id,
          mailbox_id: typeof (value as NotificationTap).mailbox_id === "string"
            ? (value as NotificationTap).mailbox_id
            : "",
        };
      }
    } catch {
      /* malformed payload */
    }
    return null;
  };

  const listener = (rawPayload: string) => {
    // Clear the native pending slot so the tap is not replayed on the next registration.
    try {
      androidBridge()?.consumePendingNotificationTap?.();
    } catch {
      /* bridge unavailable */
    }
    const tap = parse(rawPayload);
    if (tap) handler(tap);
  };
  host.__wbsNotificationTap = listener;

  try {
    const raw = androidBridge()?.consumePendingNotificationTap?.();
    const tap = parse(raw);
    if (tap) handler(tap);
  } catch {
    /* bridge unavailable */
  }

  return () => {
    if (host.__wbsNotificationTap === listener) delete host.__wbsNotificationTap;
  };
}
