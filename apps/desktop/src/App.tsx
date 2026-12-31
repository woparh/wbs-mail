import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { exit, onBackButtonPress } from "@tauri-apps/api/app";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api, errorText } from "./api";
import { parseMailto, type MailtoDraft } from "./links";
import {
  GITHUB_RELEASES_ALL_URL,
  GITHUB_RELEASES_URL,
  androidNotificationPermission,
  isAndroid,
  onAndroidFilesPicked,
  onAndroidKeyboardInset,
  onAndroidNotificationPermission,
  onAndroidNotificationTap,
  openAndroidNotificationSettings,
  openExternalUrl,
  postAndroidMailNotification,
  requestAndroidNotificationPermission,
  syncAndroidSystemBars,
  type NotificationPermissionState,
  type NotificationTap,
} from "./platform";
import type {
  ArrivalNotice,
  Bootstrap,
  ConnectOutcome,
  FolderRole,
  InboxPage,
  MessageDetail,
  MessageSummary,
  PendingAttachment,
  SendDraft,
  SyncErrorEvent,
  SyncReport,
  TranslateProviderId,
  UiPrefs,
  UnifiedQuery,
  UpdateInfo,
  UpdatePhase,
  UpdateProgress,
  WbsGlassPrefs,
} from "./types";
import { DEFAULT_ACCENT, normalizeAccent, type ThemeMode } from "./themes";
import { DEFAULT_LOGO, normalizeLogo, type LogoVariant } from "./logo";
import { applyAppLogo } from "./appIcon";
import { applyWbsGlass, normalizeWbsGlass, setWbsGlassMaximized } from "./wbsglass";
import { TitleBar } from "./components/TitleBar";
import { Rail, type HubTab } from "./components/Rail";
import { TopBar } from "./components/TopBar";
import { Welcome } from "./components/Welcome";
import { MessageList, type BulkMailAction, type ListFilter } from "./components/MessageList";
import { Reader } from "./components/Reader";
import { Compose, type ComposeSeed } from "./components/Compose";
import { ConnectWizard } from "./components/ConnectWizard";
import { Settings, type SettingsSection } from "./components/Settings";
import { About, type UpdateCheckState } from "./components/About";
import { WhatsNew } from "./components/WhatsNew";
import { AfterUpdateDialog, UpdateDialog } from "./components/UpdateDialogs";
import { Acceptance, LEGAL_ACCEPTED_KEY } from "./components/Acceptance";
import { Icon, LogoMark } from "./icons";
import { plural, providerLabel, roleLabel } from "./format";
import { LEGAL_VERSION } from "./legal";
import { normalizeTranslateProvider } from "./translate";

const PAGE_SIZE = 40;
const TOAST_MS = 4200;
const MAX_ATTACHMENT_COUNT = 20;
const MAX_ATTACHMENT_BYTES = 25 * 1024 * 1024;
const MAX_TOTAL_ATTACHMENT_BYTES = 50 * 1024 * 1024;
const THEME_KEY = "wbs-mail-theme";
const ACCENT_KEY = "wbs-mail-accent";
const LOGO_KEY = "wbs-mail-logo";
const WHATS_NEW_KEY = "wbs-mail-whats-new";
const LAST_RUN_VERSION_KEY = "wbs-mail-last-run-version";
const UPDATE_DLG_SEEN_KEY = "wbs-mail-upd-dlg-seen";
const SNOW_KEY = "wbs-mail-snow";
const WBSGLASS_KEY = "wbs-mail-wbsglass";
/** Key used by the first HyperGlass build; migrated once into WBSGLASS_KEY. */
const LEGACY_WBSGLASS_KEY = "wbs-mail-hyperglass";
const MINIMIZE_TO_TRAY_KEY = "wbs-mail-minimize-to-tray";
const NOTIFICATIONS_KEY = "wbs-mail-notifications";
const TRANSLATE_PROVIDER_KEY = "wbs-mail-translate-provider";
const TRANSLATE_AUTO_KEY = "wbs-mail-translate-auto";
const TRANSLATE_FOLDER_KEY = "wbs-mail-translate-folder";
const TRANSLATE_WARNED_KEY = "wbs-mail-translate-warned";

function newAttachmentId(): string {
  try {
    if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") {
      return crypto.randomUUID();
    }
  } catch {
    /* fall through to the time-based id */
  }
  return `${Date.now()}-${Math.random().toString(36).slice(2)}`;
}

function fileToBase64(file: File): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onerror = () => reject(new Error(`Не удалось прочитать файл «${file.name}»`));
    reader.onload = () => {
      const result = typeof reader.result === "string" ? reader.result : "";
      const comma = result.indexOf(",");
      resolve(comma >= 0 ? result.slice(comma + 1) : result);
    };
    reader.readAsDataURL(file);
  });
}

interface ToastState {
  id: number;
  kind: "ok" | "err" | "info";
  text: string;
}

function readStored(key: string, fallback: string): string {
  try {
    return window.localStorage.getItem(key) ?? fallback;
  } catch {
    return fallback;
  }
}

function writeStored(key: string, value: string): void {
  try {
    window.localStorage.setItem(key, value);
  } catch {
    /* storage unavailable: keep the in-memory value */
  }
}

function readStoredJson(key: string): unknown {
  try {
    const raw = window.localStorage.getItem(key);
    return raw ? JSON.parse(raw) : null;
  } catch {
    return null;
  }
}

export default function App() {
  const [boot, setBoot] = useState<Bootstrap | null>(null);
  const [bootError, setBootError] = useState<string | null>(null);

  const [role, setRole] = useState<FolderRole>("inbox");
  const [accountFilter, setAccountFilter] = useState<string | null>(null);
  const accountFilterRef = useRef<string | null>(accountFilter);
  accountFilterRef.current = accountFilter;
  const [filter, setFilter] = useState<ListFilter>("all");
  const [searchInput, setSearchInput] = useState("");
  const [search, setSearch] = useState("");
  const [collapseThreads, setCollapseThreads] = useState(true);
  /** Bumped whenever the set of connected mailboxes changes (account added/removed). */
  const [dataEpoch, setDataEpoch] = useState(0);
  const datasetRef = useRef<{ ids: string[] } | null>(null);

  const [page, setPage] = useState<InboxPage | null>(null);
  const [loading, setLoading] = useState(true);
  const [loadingMore, setLoadingMore] = useState(false);
  const [listError, setListError] = useState<string | null>(null);

  const [selected, setSelected] = useState<{ id: number; mailboxId: string } | null>(null);
  const [detail, setDetail] = useState<MessageDetail | null>(null);
  const [detailLoading, setDetailLoading] = useState(false);
  const [detailError, setDetailError] = useState<string | null>(null);
  const selectedRef = useRef<{ id: number; mailboxId: string } | null>(null);
  const detailSeq = useRef(0);
  const listSeq = useRef(0);

  const [syncing, setSyncing] = useState(false);
  const [outboxCount, setOutboxCount] = useState(0);

  const [toast, setToast] = useState<ToastState | null>(null);
  const [notifPermission, setNotifPermission] = useState<
    NotificationPermissionState | "unsupported"
  >(() => (isAndroid ? androidNotificationPermission() : "unsupported"));
  const notifiedIdsRef = useRef<Set<number>>(new Set());
  const [compose, setCompose] = useState<ComposeSeed | null>(null);
  const [composing, setComposing] = useState(false);
  const [composeError, setComposeError] = useState<string | null>(null);
  const [composeAttachments, setComposeAttachments] = useState<PendingAttachment[]>([]);
  const [attaching, setAttaching] = useState(false);
  const [dragActive, setDragActive] = useState(false);
  const [tab, setTab] = useState<HubTab>("mail");
  const contentRef = useRef<HTMLElement>(null);
  const [settingsSection, setSettingsSection] = useState<SettingsSection>("appearance");
  const [connectOpen, setConnectOpen] = useState(false);
  // Like WBS Kit, the documents are accepted once on first launch and are never re-asked after an
  // update; any stored revision (including one accepted by an older WBS Mail) counts as accepted.
  const [legalAccepted, setLegalAccepted] = useState(
    () => readStored(LEGAL_ACCEPTED_KEY, "") !== "",
  );
  const [whatsNewSeen, setWhatsNewSeen] = useState(() => readStored(WHATS_NEW_KEY, ""));
  const [whatsNewUnseen, setWhatsNewUnseen] = useState(false);
  const whatsNewSeenRef = useRef(whatsNewSeen);
  whatsNewSeenRef.current = whatsNewSeen;
  // ----- Auto-update (Windows installer / Android APK) + one-time «what's new after update» dialog -----
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [updateCheck, setUpdateCheck] = useState<UpdateCheckState>({
    at: null,
    ok: null,
    error: null,
  });
  const [updateOpen, setUpdateOpen] = useState(false);
  const [updatePhase, setUpdatePhase] = useState<UpdatePhase>("idle");
  const [updateProgress, setUpdateProgress] = useState<UpdateProgress | null>(null);
  const [updateError, setUpdateError] = useState<string | null>(null);
  const [updateHint, setUpdateHint] = useState<string | null>(null);
  const [afterUpdateVersion, setAfterUpdateVersion] = useState<string | null>(null);
  const composeRef = useRef<ComposeSeed | null>(compose);
  composeRef.current = compose;
  const attachmentsRef = useRef<PendingAttachment[]>(composeAttachments);
  attachmentsRef.current = composeAttachments;
  const tabRef = useRef<HubTab>(tab);
  tabRef.current = tab;
  /** True when the wizard was opened from Settings → «Почта» and should return there. */
  const returnToSettingsRef = useRef(false);

  const [accent, setAccent] = useState(() => normalizeAccent(readStored(ACCENT_KEY, DEFAULT_ACCENT)));
  const [logo, setLogo] = useState<LogoVariant>(() => normalizeLogo(readStored(LOGO_KEY, DEFAULT_LOGO)));
  const [theme, setTheme] = useState<ThemeMode>(() =>
    readStored(THEME_KEY, "dark") === "light" ? "light" : "dark",
  );
  // Snow, tray hiding and notifications are on by default (also in older profiles without the
  // keys); WBSGlass is off by default, exactly like WBS Kit.
  const [snow, setSnow] = useState<boolean>(() => readStored(SNOW_KEY, "1") !== "0");
  const [wbsglass, setWbsglass] = useState<WbsGlassPrefs>(() =>
    normalizeWbsGlass(
      readStoredJson(WBSGLASS_KEY) ?? readStoredJson(LEGACY_WBSGLASS_KEY),
    ),
  );
  const [minimizeToTray, setMinimizeToTray] = useState<boolean>(
    () => readStored(MINIMIZE_TO_TRAY_KEY, "1") !== "0",
  );
  const [notificationsOn, setNotificationsOn] = useState<boolean>(
    () => readStored(NOTIFICATIONS_KEY, "1") !== "0",
  );
  const notificationsOnRef = useRef(notificationsOn);
  notificationsOnRef.current = notificationsOn;
  // Translation settings: free Google by default, auto-translation off, warning not dismissed.
  const [translateProvider, setTranslateProvider] = useState<TranslateProviderId>(() =>
    normalizeTranslateProvider(readStored(TRANSLATE_PROVIDER_KEY, "google_free")),
  );
  const [translateAuto, setTranslateAuto] = useState<boolean>(
    () => readStored(TRANSLATE_AUTO_KEY, "0") === "1",
  );
  const [translateFolderId, setTranslateFolderId] = useState<string>(() =>
    readStored(TRANSLATE_FOLDER_KEY, ""),
  );
  const [translateWarned, setTranslateWarned] = useState<boolean>(
    () => readStored(TRANSLATE_WARNED_KEY, "0") === "1",
  );
  const [prefsReady, setPrefsReady] = useState(false);
  const prefsRef = useRef<UiPrefs>({});
  const saveQueueRef = useRef<Promise<void>>(Promise.resolve());
  const [now, setNow] = useState(() => new Date());

  const mirrorPrefs = useCallback((prefs: UiPrefs) => {
    if (typeof prefs.theme === "string") writeStored(THEME_KEY, prefs.theme);
    if (typeof prefs.accent === "string") writeStored(ACCENT_KEY, prefs.accent);
    if (typeof prefs.logo === "string") writeStored(LOGO_KEY, prefs.logo);
    if (typeof prefs.legal_accepted === "string") {
      writeStored(LEGAL_ACCEPTED_KEY, prefs.legal_accepted);
    }
    if (typeof prefs.whats_new_seen === "string") {
      writeStored(WHATS_NEW_KEY, prefs.whats_new_seen);
    }
    if (typeof prefs.last_run_version === "string") {
      writeStored(LAST_RUN_VERSION_KEY, prefs.last_run_version);
    }
    if (typeof prefs.snow === "boolean") {
      writeStored(SNOW_KEY, prefs.snow ? "1" : "0");
    }
    if (typeof prefs.minimize_to_tray === "boolean") {
      writeStored(MINIMIZE_TO_TRAY_KEY, prefs.minimize_to_tray ? "1" : "0");
    }
    if (typeof prefs.notifications === "boolean") {
      writeStored(NOTIFICATIONS_KEY, prefs.notifications ? "1" : "0");
    }
    if (typeof prefs.translate_provider === "string") {
      writeStored(TRANSLATE_PROVIDER_KEY, normalizeTranslateProvider(prefs.translate_provider));
    }
    if (typeof prefs.translate_auto === "boolean") {
      writeStored(TRANSLATE_AUTO_KEY, prefs.translate_auto ? "1" : "0");
    }
    if (typeof prefs.translate_folder_id === "string") {
      writeStored(TRANSLATE_FOLDER_KEY, prefs.translate_folder_id);
    }
    if (typeof prefs.translate_warned === "boolean") {
      writeStored(TRANSLATE_WARNED_KEY, prefs.translate_warned ? "1" : "0");
    }
    if (prefs.wbsglass && typeof prefs.wbsglass === "object") {
      writeStored(WBSGLASS_KEY, JSON.stringify(prefs.wbsglass));
      try {
        window.localStorage.removeItem(LEGACY_WBSGLASS_KEY);
      } catch {
        /* localStorage unavailable in a plain preview */
      }
    }
  }, []);

  /** Persists a partial preference change to localStorage (instant) and app data (durable). */
  const persistPrefs = useCallback(
    (patch: Partial<UiPrefs>) => {
      prefsRef.current = { ...prefsRef.current, ...patch };
      mirrorPrefs(patch);
      const snapshot = { ...prefsRef.current };
      saveQueueRef.current = saveQueueRef.current
        .then(async () => {
          await api.saveUiPrefs(snapshot);
        })
        .catch(() => {
          /* browser preview or unavailable app data folder: localStorage still keeps the value */
        });
    },
    [mirrorPrefs],
  );

  // Hydrate durable preferences from app data once, then mirror them into the WebView profile.
  // Values already in localStorage are used as a fallback for upgrades from older versions.
  useEffect(() => {
    let disposed = false;
    (async () => {
      let remote: UiPrefs | null = null;
      try {
        remote = await api.loadUiPrefs();
      } catch {
        remote = null;
      }
      if (disposed) return;
      const pick = (remoteValue: string | null | undefined, key: string, fallback: string) =>
        typeof remoteValue === "string" && remoteValue ? remoteValue : readStored(key, fallback);
      const nextTheme: ThemeMode = pick(remote?.theme, THEME_KEY, "dark") === "light" ? "light" : "dark";
      const nextAccent = normalizeAccent(pick(remote?.accent, ACCENT_KEY, DEFAULT_ACCENT));
      const nextLogo = normalizeLogo(pick(remote?.logo, LOGO_KEY, DEFAULT_LOGO));
      const nextLegal = pick(remote?.legal_accepted, LEGAL_ACCEPTED_KEY, "");
      const nextWhatsNew = pick(remote?.whats_new_seen, WHATS_NEW_KEY, "");
      const nextLastRun = pick(remote?.last_run_version, LAST_RUN_VERSION_KEY, "");
      const nextSnow =
        typeof remote?.snow === "boolean" ? remote.snow : readStored(SNOW_KEY, "1") !== "0";
      const storedWbsGlass =
        readStoredJson(WBSGLASS_KEY) ?? readStoredJson(LEGACY_WBSGLASS_KEY);
      const nextWbsGlass = normalizeWbsGlass(
        remote?.wbsglass != null
          ? remote.wbsglass
          : remote?.hyperglass != null
            ? remote.hyperglass
            : storedWbsGlass,
      );
      const nextMinimizeToTray =
        typeof remote?.minimize_to_tray === "boolean"
          ? remote.minimize_to_tray
          : readStored(MINIMIZE_TO_TRAY_KEY, "1") !== "0";
      const nextNotifications =
        typeof remote?.notifications === "boolean"
          ? remote.notifications
          : readStored(NOTIFICATIONS_KEY, "1") !== "0";
      const nextTranslateProvider = normalizeTranslateProvider(
        typeof remote?.translate_provider === "string"
          ? remote.translate_provider
          : readStored(TRANSLATE_PROVIDER_KEY, "google_free"),
      );
      const nextTranslateAuto =
        typeof remote?.translate_auto === "boolean"
          ? remote.translate_auto
          : readStored(TRANSLATE_AUTO_KEY, "0") === "1";
      const nextTranslateFolder =
        typeof remote?.translate_folder_id === "string"
          ? remote.translate_folder_id
          : readStored(TRANSLATE_FOLDER_KEY, "");
      const nextTranslateWarned =
        typeof remote?.translate_warned === "boolean"
          ? remote.translate_warned
          : readStored(TRANSLATE_WARNED_KEY, "0") === "1";
      prefsRef.current = {
        theme: nextTheme,
        accent: nextAccent,
        logo: nextLogo,
        legal_accepted: nextLegal,
        whats_new_seen: nextWhatsNew,
        last_run_version: nextLastRun,
        snow: nextSnow,
        wbsglass: nextWbsGlass,
        minimize_to_tray: nextMinimizeToTray,
        notifications: nextNotifications,
        translate_provider: nextTranslateProvider,
        translate_auto: nextTranslateAuto,
        translate_folder_id: nextTranslateFolder,
        translate_warned: nextTranslateWarned,
      };
      mirrorPrefs(prefsRef.current);
      setTheme(nextTheme);
      setAccent(nextAccent);
      setLogo(nextLogo);
      setLegalAccepted(nextLegal !== "");
      setWhatsNewSeen(nextWhatsNew);
      setSnow(nextSnow);
      setWbsglass(nextWbsGlass);
      setMinimizeToTray(nextMinimizeToTray);
      setNotificationsOn(nextNotifications);
      notificationsOnRef.current = nextNotifications;
      setTranslateProvider(nextTranslateProvider);
      setTranslateAuto(nextTranslateAuto);
      setTranslateFolderId(nextTranslateFolder);
      setTranslateWarned(nextTranslateWarned);
      setPrefsReady(true);
    })().catch(() => {
      if (!disposed) setPrefsReady(true);
    });
    return () => {
      disposed = true;
    };
  }, [mirrorPrefs]);

  // ----- Theme + accent + logo -----
  useEffect(() => {
    const root = document.documentElement;
    root.dataset.accent = accent;
    root.dataset.theme = theme;
    root.dataset.logo = logo;
    syncAndroidSystemBars(theme === "dark");
    if (prefsReady) persistPrefs({ accent, theme, logo });
  }, [accent, logo, persistPrefs, prefsReady, theme]);

  // The chosen logo is also the app icon: taskbar / Alt+Tab window icon and the Windows toast icon.
  useEffect(() => {
    if (!prefsReady || isAndroid) return;
    void applyAppLogo(logo);
  }, [logo, prefsReady]);

  // Windows: re-tint the native acrylic backdrop for the theme, or clear it while WBSGlass is on
  // so the desktop shows through the transparent window (the Rust setup already applied the saved
  // mode before the web view loaded, so wait for hydration to avoid a flash of Acrylic).
  useEffect(() => {
    if (isAndroid || !prefsReady) return;
    void api.setGlassTint(theme, wbsglass.on).catch(() => {
      /* native backdrop unavailable (browser preview or non-Windows) */
    });
  }, [theme, wbsglass.on, prefsReady]);

  // ----- WBSGlass glass mode + snow + tray/notification settings -----
  // Applied after hydration and whenever the committed parameters change; slider previews call
  // applyWbsGlass directly from Settings, so this effect does not need transient values.
  useEffect(() => {
    applyWbsGlass(wbsglass);
  }, [wbsglass]);

  const previewWbsGlass = useCallback((next: WbsGlassPrefs) => {
    applyWbsGlass(next);
  }, []);

  const commitWbsGlass = useCallback(
    (next: WbsGlassPrefs) => {
      const normalized = normalizeWbsGlass(next);
      setWbsglass(normalized);
      persistPrefs({ wbsglass: normalized });
    },
    [persistPrefs],
  );

  const changeSnow = useCallback(
    (next: boolean) => {
      setSnow(next);
      persistPrefs({ snow: next });
    },
    [persistPrefs],
  );

  const changeMinimizeToTray = useCallback(
    (next: boolean) => {
      setMinimizeToTray(next);
      persistPrefs({ minimize_to_tray: next });
    },
    [persistPrefs],
  );

  const changeNotifications = useCallback(
    (next: boolean) => {
      setNotificationsOn(next);
      notificationsOnRef.current = next;
      persistPrefs({ notifications: next });
      if (next && isAndroid && androidNotificationPermission() === "prompt") {
        requestAndroidNotificationPermission();
      }
    },
    [persistPrefs],
  );

  const changeTranslateProvider = useCallback(
    (next: TranslateProviderId) => {
      setTranslateProvider(next);
      persistPrefs({ translate_provider: next });
    },
    [persistPrefs],
  );

  const changeTranslateAuto = useCallback(
    (next: boolean) => {
      setTranslateAuto(next);
      persistPrefs({ translate_auto: next });
    },
    [persistPrefs],
  );

  const changeTranslateFolder = useCallback(
    (next: string) => {
      setTranslateFolderId(next);
      persistPrefs({ translate_folder_id: next.trim() });
    },
    [persistPrefs],
  );

  const changeTranslateWarned = useCallback(
    (next: boolean) => {
      setTranslateWarned(next);
      persistPrefs({ translate_warned: next });
    },
    [persistPrefs],
  );

  // The native close handler hides the window while this is on; keep Rust in sync after hydration.
  useEffect(() => {
    if (isAndroid || !prefsReady) return;
    void api.setTrayBehavior(minimizeToTray).catch(() => {
      /* browser preview or non-desktop platform */
    });
  }, [minimizeToTray, prefsReady]);

  // «Отключать преломление по краям в развёрнутых окнах» needs the real window state.
  useEffect(() => {
    if (isAndroid) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    try {
      const win = getCurrentWindow();
      const sync = () => {
        win
          .isMaximized()
          .then((value) => {
            if (!disposed) setWbsGlassMaximized(value);
          })
          .catch(() => {});
      };
      sync();
      win
        .onResized(sync)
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

  // On Android the keyboard overlays the edge-to-edge WebView instead of resizing it.
  // MainActivity reports the IME inset so bottom sheets (compose) lift above the keyboard.
  useEffect(() => {
    if (!isAndroid) return;
    const root = document.documentElement;
    return onAndroidKeyboardInset((cssPixels) => {
      const px = Math.max(0, Math.round(cssPixels));
      root.style.setProperty("--keyboard-inset", `${px}px`);
      // CSS has no conditionals on variable values: expose "keyboard is open" as an attribute
      // so the connect wizard can switch to its compact layout in a short landscape strip.
      if (px > 0) root.setAttribute("data-kb", "1");
      else root.removeAttribute("data-kb");
    });
  }, []);

  // Every hub tab («Настройки», «О программе», «Что нового») starts at the top: the shared
  // .content scroller kept the previous page's offset, so «Что нового» could open in the
  // middle of last release's list.
  useEffect(() => {
    contentRef.current?.scrollTo({ top: 0 });
  }, [tab]);

  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), 30_000);
    return () => window.clearInterval(timer);
  }, []);

  // ----- Toast auto dismiss -----
  useEffect(() => {
    if (!toast) return;
    const timer = window.setTimeout(() => {
      setToast((current) => (current && current.id === toast.id ? null : current));
    }, TOAST_MS);
    return () => window.clearTimeout(timer);
  }, [toast]);

  const notify = useCallback((kind: ToastState["kind"], text: string) => {
    setToast({ id: Date.now() + Math.random(), kind, text });
  }, []);

  // ----- New-mail arrivals: always real system notifications, never an in-app banner -----
  // Android → NotificationCompat channel in MainActivity. Windows → native WinRT toasts are
  // shown by the Rust background sync (single path for manual and background passes), so the
  // web view deliberately does nothing here on desktop to avoid duplicate toasts.
  const bootRef = useRef<Bootstrap | null>(boot);
  bootRef.current = boot;

  const handleArrivals = useCallback(
    (notices: ArrivalNotice[] | undefined) => {
      if (!isAndroid) return;
      if (!notices || notices.length === 0) return;
      const currentBoot = bootRef.current;
      for (const notice of notices) {
        if (notifiedIdsRef.current.has(notice.message_id)) continue;
        notifiedIdsRef.current.add(notice.message_id);
        // Notifications switched off in Settings: still remember the letter as processed so it
        // does not pop up as a backlog when notifications are enabled again.
        if (!notificationsOnRef.current) continue;
        const account = currentBoot?.accounts.find(
          (item) => item.account.id === notice.account_id,
        )?.account;
        const mailbox = account ? providerLabel(account.provider) : notice.account_name || "Почта";
        const sender =
          notice.from_name.trim() || notice.from_email.trim() || "Новый отправитель";
        const payload = {
          message_id: notice.message_id,
          mailbox_id: notice.mailbox_id,
          sender,
          sender_email: notice.from_email,
          subject: notice.subject || "Без темы",
          snippet: notice.snippet,
          mailbox,
          address: notice.account_email,
          has_attachments: notice.has_attachments,
        };
        const permission = androidNotificationPermission();
        setNotifPermission(permission);
        if (permission === "granted" && postAndroidMailNotification(payload)) continue;
        // Android without notification access: the OS cannot show anything. Ask via the
        // system dialog once, otherwise point the user to the folder-menu toggle.
        if (permission === "prompt") requestAndroidNotificationPermission();
        else notify("info", "Уведомления выключены — включите их в меню папок");
      }
    },
    [notify],
  );

  // Android: system permission result, settings round-trip and first-launch request.
  useEffect(() => {
    if (!isAndroid) return;
    const refresh = () => setNotifPermission(androidNotificationPermission());
    const off = onAndroidNotificationPermission((granted) => {
      setNotifPermission(granted ? "granted" : "denied");
      if (granted) notify("ok", "Уведомления о новых письмах включены");
      else notify("info", "Уведомления выключены — включите их в меню папок");
    });
    window.addEventListener("focus", refresh);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      off();
      window.removeEventListener("focus", refresh);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, [notify]);

  useEffect(() => {
    if (!isAndroid || !boot || !notificationsOnRef.current) return;
    // First launch: ask once through the system dialog after the UI has loaded.
    if (androidNotificationPermission() === "prompt") requestAndroidNotificationPermission();
  }, [boot]);

  const clearSelection = useCallback(() => {
    selectedRef.current = null;
    setSelected(null);
    setDetail(null);
    setDetailError(null);
    setDetailLoading(false);
    detailSeq.current += 1;
  }, []);

  /**
   * Applies a fresh bootstrap. When the connected mailboxes change (an account is added or
   * removed) or the selected filter disappears, views reset and a new data epoch refetches.
   */
  const applyBootstrap = useCallback(
    (next: Bootstrap) => {
      const previous = datasetRef.current;
      const nextIds = next.accounts.map((item) => item.account.id);
      if (previous) {
        const accountsChanged =
          previous.ids.length !== nextIds.length ||
          previous.ids.some((id, index) => id !== nextIds[index]);
        const filterId = accountFilterRef.current;
        const filterGone = filterId !== null && !nextIds.includes(filterId);
        if (filterGone) {
          setRole("inbox");
          setAccountFilter(null);
          setFilter("all");
          setSearchInput("");
          setSearch("");
          clearSelection();
        }
        if (accountsChanged) setDataEpoch((value) => value + 1);
      }
      datasetRef.current = { ids: nextIds };
      setBoot(next);
    },
    [clearSelection],
  );

  // ----- Data loading -----
  const refreshBootstrap = useCallback(async () => {
    try {
      const next = await api.bootstrap();
      applyBootstrap(next);
      setBootError(null);
    } catch (error) {
      setBootError(errorText(error));
    }
  }, [applyBootstrap]);

  const refreshOutbox = useCallback(async () => {
    try {
      const items = await api.listOutbox(null);
      setOutboxCount(items.length);
    } catch {
      /* non-critical */
    }
  }, []);

  const initialLoad = useCallback(async () => {
    setBootError(null);
    try {
      const next = await api.bootstrap();
      applyBootstrap(next);
    } catch (error) {
      setBootError(errorText(error));
    }
  }, [applyBootstrap]);

  useEffect(() => {
    void initialLoad();
    void refreshOutbox();
  }, [initialLoad, refreshOutbox]);

  // Debounce the search field before it reaches the FTS query.
  useEffect(() => {
    const timer = window.setTimeout(() => setSearch(searchInput), 220);
    return () => window.clearTimeout(timer);
  }, [searchInput]);

  const buildQuery = useCallback(
    (cursor: string | null = null, limit = PAGE_SIZE): UnifiedQuery => ({
      role,
      account_ids: accountFilter ? [accountFilter] : [],
      mailbox_id: null,
      unread_only: filter === "unread",
      flagged_only: filter === "flagged",
      has_attachments_only: false,
      search: search.trim() ? search.trim() : null,
      collapse_threads: collapseThreads,
      limit,
      cursor,
    }),
    [role, accountFilter, filter, search, collapseThreads],
  );

  const realSupported = boot?.real_accounts_supported ?? null;

  const fetchFirstPage = useCallback(async () => {
    const seq = ++listSeq.current;
    if (realSupported === null) return;
    if (!realSupported) {
      setPage({ items: [], next_cursor: null, total: 0 });
      setListError(null);
      setLoading(false);
      return;
    }
    setLoading(true);
    setListError(null);
    try {
      const result = await api.listInbox(buildQuery());
      if (seq !== listSeq.current) return;
      setPage(result);
    } catch (error) {
      if (seq !== listSeq.current) return;
      setListError(errorText(error));
    } finally {
      if (seq === listSeq.current) setLoading(false);
    }
    // `dataEpoch` is a deliberate dependency: switching engines must refetch even when the
    // query object itself (role/filter/search) stayed the same.
  }, [buildQuery, dataEpoch, realSupported]);

  useEffect(() => {
    void fetchFirstPage();
  }, [fetchFirstPage]);

  const fetchFirstPageRef = useRef(fetchFirstPage);
  fetchFirstPageRef.current = fetchFirstPage;

  // Background sync completion → refresh accounts and the visible list.
  useEffect(() => {
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    let refreshTimer: number | undefined;

    const scheduleRefresh = () => {
      if (refreshTimer) window.clearTimeout(refreshTimer);
      refreshTimer = window.setTimeout(() => {
        void refreshBootstrap();
        void fetchFirstPageRef.current();
        void refreshOutbox();
      }, 160);
    };

    const register = <T,>(event: string, handler: (payload: T) => void) => {
      listen<T>(event, (message) => handler(message.payload))
        .then((unlisten) => {
          if (disposed) unlisten();
          else unlisteners.push(unlisten);
        })
        .catch(() => {
          /* not running inside Tauri */
        });
    };

    register<SyncReport>("mail:synced", (payload) => {
      scheduleRefresh();
      handleArrivals(payload.new_arrivals ?? []);
    });
    register<SyncErrorEvent>("mail:sync-error", (payload) => {
      notify("err", `Ошибка синхронизации: ${payload.message}`);
    });

    return () => {
      disposed = true;
      unlisteners.forEach((unlisten) => unlisten());
      if (refreshTimer) window.clearTimeout(refreshTimer);
    };
  }, [handleArrivals, notify, refreshBootstrap, refreshOutbox]);

  const refreshAfterAction = useCallback(async () => {
    await Promise.all([fetchFirstPageRef.current(), refreshBootstrap(), refreshOutbox()]);
  }, [refreshBootstrap, refreshOutbox]);

  // ----- List actions -----
  const loadMore = async () => {
    if (!page?.next_cursor || loadingMore) return;
    setLoadingMore(true);
    const seq = listSeq.current;
    try {
      const next = await api.listInbox(buildQuery(page.next_cursor));
      if (seq !== listSeq.current) return;
      setPage((previous) => {
        if (!previous) return next;
        const seen = new Set(previous.items.map((item) => item.id));
        const merged = [...previous.items, ...next.items.filter((item) => !seen.has(item.id))];
        return { items: merged, next_cursor: next.next_cursor, total: next.total };
      });
    } catch (error) {
      notify("err", errorText(error));
    } finally {
      setLoadingMore(false);
    }
  };

  const patchMessageLocal = useCallback(
    (id: number, update: (message: MessageSummary) => MessageSummary) => {
      setPage((previous) =>
        previous
          ? {
              ...previous,
              items: previous.items.map((item) => (item.id === id ? update(item) : item)),
            }
          : previous,
      );
      setDetail((previous) =>
        previous && previous.summary.id === id
          ? { ...previous, summary: update(previous.summary) }
          : previous,
      );
    },
    [],
  );

  /** Optimistically flips the read flag of a message that is already in view. */
  const setSeenLocal = useCallback(
    (message: MessageSummary, seen: boolean) => {
      if (message.flags.seen === seen) return;
      const delta = seen ? -1 : 1;
      patchMessageLocal(message.id, (item) =>
        item.flags.seen === seen
          ? item
          : {
              ...item,
              flags: { ...item.flags, seen },
              thread_unread: Math.max(0, item.thread_unread + delta),
            },
      );
      setBoot((previous) =>
        previous
          ? {
              ...previous,
              accounts: previous.accounts.map((overview) =>
                overview.account.id === message.account_id
                  ? { ...overview, unread: Math.max(0, overview.unread + delta) }
                  : overview,
              ),
            }
          : previous,
      );
    },
    [patchMessageLocal],
  );

  const handleRoleChange = useCallback(
    (next: FolderRole) => {
      setRole(next);
      setTab("mail");
      if (next === "flagged" && filter === "flagged") setFilter("all");
      // The open letter belongs to the previous folder; never keep it beside another
      // folder's list (on phones it would also hide the list behind the reader).
      clearSelection();
    },
    [clearSelection, filter],
  );

  const loadDetail = useCallback(
    async (id: number, mailboxId: string) => {
      const seq = ++detailSeq.current;
      selectedRef.current = { id, mailboxId };
      setSelected(selectedRef.current);
      setDetail(null);
      setDetailError(null);
      setDetailLoading(true);
      try {
        const result = await api.openMessage(id);
        if (seq !== detailSeq.current) return;
        if (!result) {
          setDetailError("Письмо не найдено в локальном кеше.");
          setDetailLoading(false);
          return;
        }
        const nextSelected = {
          id: result.summary.id,
          mailboxId: result.summary.mailbox_id,
        };
        selectedRef.current = nextSelected;
        setSelected(nextSelected);
        setDetail(result);
        setDetailLoading(false);
        if (!result.summary.flags.seen) {
          // Optimistic read receipt; the background sync replays \Seen to the server.
          patchMessageLocal(result.summary.id, (item) =>
            item.flags.seen
              ? item
              : {
                  ...item,
                  flags: { ...item.flags, seen: true },
                  thread_unread: Math.max(0, item.thread_unread - 1),
                },
          );
          setDetail((previous) =>
            previous
              ? {
                  ...previous,
                  summary: {
                    ...previous.summary,
                    flags: { ...previous.summary.flags, seen: true },
                  },
                }
              : previous,
          );
          setBoot((previous) =>
            previous
              ? {
                  ...previous,
                  accounts: previous.accounts.map((overview) =>
                    overview.account.id === result.summary.account_id
                      ? { ...overview, unread: Math.max(0, overview.unread - 1) }
                      : overview,
                  ),
                }
              : previous,
          );
          try {
            await api.setSeen(result.summary.id, result.summary.mailbox_id, true);
          } catch {
            /* the refresh below reconciles with the store */
          }
        }
      } catch (error) {
        if (seq !== detailSeq.current) return;
        setDetailError(errorText(error));
        setDetailLoading(false);
      }
    },
    [patchMessageLocal],
  );

  const selectMessage = useCallback(
    async (message: MessageSummary) => {
      await loadDetail(message.id, message.mailbox_id);
    },
    [loadDetail],
  );

  /** Opens a letter from a notification: bring the unified Inbox into view and load it. */
  const openMessageFromNotification = useCallback(
    async (messageId: number, mailboxId: string) => {
      setRole("inbox");
      setFilter("all");
      setSearchInput("");
      setSearch("");
      setAccountFilter(null);
      await loadDetail(messageId, mailboxId);
    },
    [loadDetail],
  );

  const openMessageRef = useRef(openMessageFromNotification);
  openMessageRef.current = openMessageFromNotification;

  // Android: tapping a WBS Mail system notification (or launching from one) opens that letter.
  useEffect(() => {
    if (!isAndroid) return;
    return onAndroidNotificationTap((tap) => {
      void openMessageRef.current(tap.message_id, tap.mailbox_id);
    });
  }, []);

  // Windows: clicking a toast body or its «Открыть письмо» button opens that letter.
  useEffect(() => {
    if (isAndroid) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    listen<NotificationTap>("mail:notification-tap", (message) => {
      const tap = message.payload;
      if (tap && typeof tap.message_id === "number" && tap.message_id > 0) {
        void openMessageRef.current(tap.message_id, tap.mailbox_id ?? "");
      }
    })
      .then((off) => {
        if (disposed) {
          off();
          return;
        }
        unlisten = off;
        // The window may have just been recreated by a toast click: tell Rust the listener is
        // ready so a queued `mail:notification-tap` is delivered now instead of being lost.
        void api.mainReady().catch(() => {
          /* not running inside Tauri */
        });
      })
      .catch(() => {
        /* not running inside Tauri */
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const fixNotifications = useCallback(() => {
    if (!isAndroid) return;
    const state = androidNotificationPermission();
    if (state === "prompt") requestAndroidNotificationPermission();
    else if (state === "denied") openAndroidNotificationSettings();
  }, []);

  const toggleStar = useCallback(
    async (message: MessageSummary) => {
      const next = !message.flags.flagged;
      patchMessageLocal(message.id, (item) => ({
        ...item,
        flags: { ...item.flags, flagged: next },
      }));
      try {
        await api.setFlagged(message.id, message.mailbox_id, next);
      } catch (error) {
        notify("err", errorText(error));
      }
      await refreshAfterAction();
    },
    [notify, patchMessageLocal, refreshAfterAction],
  );

  const toggleSeen = useCallback(
    async (message: MessageSummary) => {
      const next = !message.flags.seen;
      setSeenLocal(message, next);
      try {
        await api.setSeen(message.id, message.mailbox_id, next);
      } catch (error) {
        notify("err", errorText(error));
      }
      await refreshAfterAction();
    },
    [notify, refreshAfterAction, setSeenLocal],
  );

  const archiveMessage = useCallback(
    async (message: MessageSummary) => {
      try {
        await api.archive(message.id, message.mailbox_id);
        if (selectedRef.current?.id === message.id) clearSelection();
        notify("ok", "Письмо перемещено в архив");
        await refreshAfterAction();
      } catch (error) {
        notify("err", errorText(error));
      }
    },
    [clearSelection, notify, refreshAfterAction],
  );

  const trashMessage = useCallback(
    async (message: MessageSummary) => {
      const permanent = message.mailbox_role === "trash";
      try {
        await api.trash(message.id, message.mailbox_id);
        if (selectedRef.current?.id === message.id) clearSelection();
        notify("ok", permanent ? "Письмо удалено навсегда" : "Письмо перемещено в корзину");
        await refreshAfterAction();
      } catch (error) {
        notify("err", errorText(error));
      }
    },
    [clearSelection, notify, refreshAfterAction],
  );

  /** Applies one action («прочитано», «в архив», «в корзину») to every selected letter. */
  const bulkAction = useCallback(
    async (action: BulkMailAction, messages: MessageSummary[]) => {
      if (messages.length === 0) return;
      let ok = 0;
      let failed = 0;
      let trashed = 0;
      let deleted = 0;
      const moved = new Set<number>();
      for (const message of messages) {
        try {
          if (action === "read") {
            await api.setSeen(message.id, message.mailbox_id, true);
          } else if (action === "unread") {
            await api.setSeen(message.id, message.mailbox_id, false);
          } else if (action === "archive") {
            await api.archive(message.id, message.mailbox_id);
            moved.add(message.id);
          } else {
            const permanent = role === "trash" || message.mailbox_role === "trash";
            if (permanent) {
              await api.deleteForever(message.id, message.mailbox_id);
              deleted += 1;
            } else {
              await api.trash(message.id, message.mailbox_id);
              trashed += 1;
            }
            moved.add(message.id);
          }
          ok += 1;
        } catch {
          failed += 1;
        }
      }
      // Archive/trash (from any folder) remove the letter from the current list, so an open
      // Reader on that letter must be closed too — otherwise its buttons act on a stale mailbox.
      if (
        (action === "archive" || action === "trash") &&
        selectedRef.current &&
        moved.has(selectedRef.current.id)
      ) {
        clearSelection();
      }
      const noun = (n: number) => plural(n, "письмо", "письма", "писем");
      const done =
        action === "read"
          ? `Отмечено прочитанным: ${ok} ${noun(ok)}`
          : action === "unread"
            ? `Отмечено непрочитанным: ${ok} ${noun(ok)}`
            : action === "archive"
              ? `Перемещено в архив: ${ok} ${noun(ok)}`
              : deleted > 0 && trashed > 0
                ? `Удалено навсегда: ${deleted}, перемещено в корзину: ${trashed}`
                : deleted > 0
                  ? `Удалено навсегда: ${deleted} ${noun(deleted)}`
                  : `Перемещено в корзину: ${trashed} ${noun(trashed)}`;
      if (failed > 0) {
        notify(
          "err",
          ok > 0
            ? `${done}. Не удалось обработать ${failed} ${noun(failed)}`
            : `Не удалось обработать ${failed} ${noun(failed)}`,
        );
      } else {
        notify("ok", done);
      }
      await refreshAfterAction();
    },
    [clearSelection, notify, refreshAfterAction, role],
  );

  const syncAll = useCallback(async (silent = false) => {
    if (syncing) return;
    setSyncing(true);
    try {
      let flushed = 0;
      try {
        const flush = await api.flushOutbox(null);
        flushed = flush.sent;
      } catch {
        /* the outbox flush is best-effort; sync still proceeds */
      }
      const results = await api.syncAll();
      const failed = results.filter((item) => !item.ok);
      const newMessages = results.reduce(
        (sum, item) => sum + (item.report?.new_messages ?? 0),
        0,
      );
      handleArrivals(results.flatMap((item) => item.report?.new_arrivals ?? []));
      await refreshAfterAction();
      if (!silent) {
        if (failed.length > 0) {
          notify(
            "err",
            `Не удалось синхронизировать ${failed.length} ${plural(failed.length, "ящик", "ящика", "ящиков")}: ${failed[0].error ?? "неизвестная ошибка"}`,
          );
        } else {
          const parts = [
            `Синхронизация завершена: новых писем — ${newMessages}`,
            flushed > 0 ? `отправлено из очереди — ${flushed}` : null,
          ].filter(Boolean);
          notify("ok", parts.join(", "));
        }
      }
    } catch (error) {
      if (!silent) notify("err", errorText(error));
    } finally {
      setSyncing(false);
    }
  }, [handleArrivals, notify, refreshAfterAction, syncing]);

  const syncAllRef = useRef(syncAll);
  syncAllRef.current = syncAll;
  const syncAccountKey =
    boot?.real_accounts_supported && boot.accounts.length > 0
      ? boot.accounts.map((item) => item.account.id).join(",")
      : "";
  // Real mailboxes refresh on their own: right after launch, when the app returns to the
  // foreground and periodically while it is open. Manual sync buttons still show a summary toast;
  // background passes stay quiet so an offline phone does not repeat the same error every minute.
  // Windows: mail is received by the Rust background scheduler (also with the window closed),
  // which emits `mail:synced` to refresh an open UI, so the web view needs no timer of its own.
  useEffect(() => {
    if (!isAndroid || !syncAccountKey) return;
    let disposed = false;
    const run = () => {
      if (disposed || document.hidden) return;
      void syncAllRef.current(true);
    };
    const first = window.setTimeout(run, 600);
    const period = 60_000;
    const timer = window.setInterval(run, period);
    const onVisible = () => {
      if (!document.hidden) run();
    };
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("focus", onVisible);
    return () => {
      disposed = true;
      window.clearTimeout(first);
      window.clearInterval(timer);
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("focus", onVisible);
    };
  }, [syncAccountKey]);

  // ----- Attachments: file picker, Android picker and Explorer drag-and-drop -----
  const appendAttachments = useCallback(
    (items: PendingAttachment[]) => {
      if (items.length === 0) return;
      const current = attachmentsRef.current;
      let total = current.reduce((sum, item) => sum + item.size, 0);
      const next = [...current];
      const errors: string[] = [];
      for (const item of items) {
        if (next.length >= MAX_ATTACHMENT_COUNT) {
          errors.push(`Можно прикрепить не больше ${MAX_ATTACHMENT_COUNT} файлов.`);
          break;
        }
        if (item.size > MAX_ATTACHMENT_BYTES) {
          errors.push(`Файл «${item.filename}» больше 25 МБ — не прикреплён.`);
          continue;
        }
        if (total + item.size > MAX_TOTAL_ATTACHMENT_BYTES) {
          errors.push(`Файл «${item.filename}» не прикреплён: суммарный размер вложений больше 50 МБ.`);
          continue;
        }
        next.push(item);
        total += item.size;
      }
      if (next.length !== current.length) {
        attachmentsRef.current = next;
        setComposeAttachments(next);
      }
      errors.forEach((message) => notify("err", message));
    },
    [notify],
  );

  const onAttachFiles = useCallback(
    async (files: File[]) => {
      if (files.length === 0) return;
      setAttaching(true);
      const items: PendingAttachment[] = [];
      const errors: string[] = [];
      for (const file of files) {
        if (file.size > MAX_ATTACHMENT_BYTES) {
          errors.push(`Файл «${file.name}» больше 25 МБ — не прикреплён.`);
          continue;
        }
        try {
          const dataBase64 = await fileToBase64(file);
          items.push({
            id: newAttachmentId(),
            filename: file.name || "файл",
            mime: file.type || "application/octet-stream",
            size: file.size,
            dataBase64,
          });
        } catch (error) {
          errors.push(errorText(error));
        }
      }
      setAttaching(false);
      if (composeRef.current) appendAttachments(items);
      errors.forEach((message) => notify("err", message));
    },
    [appendAttachments, notify],
  );

  const removeAttachment = useCallback((id: string) => {
    const next = attachmentsRef.current.filter((item) => item.id !== id);
    attachmentsRef.current = next;
    setComposeAttachments(next);
  }, []);

  // Android: the native document picker returns files through window.__wbsFilesPicked.
  useEffect(() => {
    if (!isAndroid) return;
    return onAndroidFilesPicked((result) => {
      if (composeRef.current && result.items.length > 0) {
        appendAttachments(
          result.items.map((item) => ({
            id: newAttachmentId(),
            filename: item.name || "файл",
            mime: item.mime,
            size: item.size,
            dataBase64: item.dataBase64,
          })),
        );
      }
      result.errors.forEach((message) => notify("err", message));
    });
  }, [appendAttachments, notify]);

  /** Opens the full-page «Что нового» tab and clears the unseen dot. The banner stays for this
   *  visit when the version had not been seen yet (captured before marking as seen). */
  const openWhatsNew = useCallback((forceUnseen = false) => {
    const current = bootRef.current;
    const unseen = forceUnseen || (current ? whatsNewSeenRef.current !== current.version : false);
    setWhatsNewUnseen(unseen);
    setTab("whatsnew");
    if (current) {
      persistPrefs({ whats_new_seen: current.version });
      setWhatsNewSeen(current.version);
    }
  }, [persistPrefs]);

  const handleTabChange = useCallback(
    (next: HubTab) => {
      if (next === "whatsnew") {
        openWhatsNew(false);
        return;
      }
      setTab(next);
    },
    [openWhatsNew],
  );

  /** First-launch legal acceptance: remembered permanently (updates do not ask again). */
  const acceptLegal = useCallback(() => {
    persistPrefs({ legal_accepted: LEGAL_VERSION });
    setLegalAccepted(true);
  }, [persistPrefs]);

  const openReleases = useCallback(async () => {
    try {
      await openExternalUrl(GITHUB_RELEASES_URL);
    } catch (error) {
      notify("err", errorText(error));
    }
  }, [notify]);

  const openAllReleases = useCallback(async () => {
    try {
      await openExternalUrl(GITHUB_RELEASES_ALL_URL);
    } catch (error) {
      notify("err", errorText(error));
    }
  }, [notify]);

  /** Checks GitHub Releases for a signed Windows build. The update dialog opens automatically
   *  once per version (like WBS Kit), manual checks always open it, and the About card keeps the
   *  last check time / error. */
  const checkUpdates = useCallback(
    async (manual: boolean): Promise<UpdateInfo | null> => {
      setCheckingUpdate(true);
      try {
        const info = await api.checkForUpdate();
        setUpdateInfo(info);
        setUpdateCheck({ at: Date.now(), ok: true, error: null });
        if (info.available) {
          setUpdateError(null);
          setUpdateProgress(null);
          setUpdateHint(null);
          setUpdatePhase("idle");
          const latest = String(info.version ?? "");
          const seen = readStored(UPDATE_DLG_SEEN_KEY, "");
          if (manual) {
            if (latest) writeStored(UPDATE_DLG_SEEN_KEY, "");
            setUpdateOpen(true);
          } else if (latest && seen !== latest) {
            setUpdateOpen(true);
          }
        } else if (manual) {
          notify("ok", `Установлена последняя версия WBS Mail — ${info.current_version}`);
        }
        return info;
      } catch (error) {
        const message = errorText(error);
        setUpdateCheck({ at: Date.now(), ok: false, error: message });
        if (manual) notify("err", message);
        return null;
      } finally {
        setCheckingUpdate(false);
      }
    },
    [notify],
  );

  const downloadUpdate = useCallback(async () => {
    if (
      updatePhase === "downloading" ||
      updatePhase === "verifying" ||
      updatePhase === "installing"
    ) {
      return;
    }
    setUpdateError(null);
    setUpdateHint(null);
    setUpdateProgress({ phase: "downloading", downloaded: 0, total: null });
    setUpdatePhase("downloading");
    try {
      await api.downloadUpdate();
      setUpdatePhase("ready");
    } catch (error) {
      setUpdateProgress(null);
      setUpdateError(errorText(error));
      setUpdatePhase("error");
    }
  }, [updatePhase]);

  const installUpdate = useCallback(async () => {
    if (updatePhase === "installing") return;
    setUpdateError(null);
    setUpdateHint(null);
    setUpdatePhase("installing");
    setUpdateProgress({ phase: "installing", downloaded: 0, total: null });
    try {
      const result = await api.installDownloadedUpdate();
      if (isAndroid) {
        // Android's system installer runs outside the app: bring the dialog back to a calm
        // "ready" state with a hint, so a cancelled install can be retried without reloading.
        setUpdatePhase("ready");
        setUpdateProgress(null);
        setUpdateHint(
          result === "settings"
            ? "Разрешите установку приложений для WBS Mail в открывшихся настройках и вернитесь — системный установщик откроется сам."
            : "Системный установщик открыт. Подтвердите установку в Android — WBS Mail обновится и запустится заново.",
        );
      }
      // On Windows the signed NSIS installer starts and the app exits; the new version
      // reopens automatically with the one-time «Обновление установлено» dialog.
    } catch (error) {
      setUpdateError(errorText(error));
      setUpdatePhase("error");
    }
  }, [isAndroid, updatePhase]);

  const closeUpdateDialog = useCallback(() => {
    if (updatePhase === "downloading" || updatePhase === "verifying" || updatePhase === "installing") {
      return;
    }
    if (updateInfo?.version) writeStored(UPDATE_DLG_SEEN_KEY, String(updateInfo.version));
    setUpdateOpen(false);
    setUpdateError(null);
    setUpdateHint(null);
    setUpdateProgress(null);
    setUpdatePhase("idle");
  }, [updateInfo?.version, updatePhase]);

  const checkUpdatesRef = useRef(checkUpdates);
  checkUpdatesRef.current = checkUpdates;
  const startupCheckedRef = useRef(false);
  const afterUpdateCheckedRef = useRef(false);
  useEffect(() => {
    if (!boot || !prefsReady) return;
    if (!afterUpdateCheckedRef.current) {
      afterUpdateCheckedRef.current = true;
      const current = boot.version;
      const lastRun =
        prefsRef.current.last_run_version ||
        prefsRef.current.whats_new_seen ||
        readStored(LAST_RUN_VERSION_KEY, "") ||
        readStored(WHATS_NEW_KEY, "");
      persistPrefs({ last_run_version: current });
      if (lastRun && lastRun !== current) setAfterUpdateVersion(current);
    }
    if (startupCheckedRef.current) return;
    startupCheckedRef.current = true;
    const timer = window.setTimeout(() => {
      void checkUpdatesRef.current(false);
    }, 2600);
    return () => window.clearTimeout(timer);
  }, [boot, persistPrefs, prefsReady]);

  // Update progress events (downloading bytes / verifying / installing phase). Both the Windows
  // updater and the Android APK download emit `mail:update-progress`, so the dialog shows real
  // bytes on Android too instead of staying at 0 KB.
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | undefined;
    listen<UpdateProgress>("mail:update-progress", (event) => {
      setUpdateProgress(event.payload);
      if (event.payload.phase === "downloading") setUpdatePhase("downloading");
      else if (event.payload.phase === "verifying") setUpdatePhase("verifying");
      else if (event.payload.phase === "installing") setUpdatePhase("installing");
    })
      .then((off) => {
        if (disposed) off();
        else unlisten = off;
      })
      .catch(() => {
        /* not running inside Tauri (browser preview) */
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  const openConnect = useCallback(() => {
    returnToSettingsRef.current = false;
    setConnectOpen(true);
  }, []);

  const openConnectFromSettings = useCallback(() => {
    returnToSettingsRef.current = true;
    setConnectOpen(true);
  }, []);

  const closeConnect = useCallback(() => {
    setConnectOpen(false);
    if (returnToSettingsRef.current) {
      returnToSettingsRef.current = false;
      setSettingsSection("accounts");
      setTab("settings");
    }
  }, []);

  const handleConnected = useCallback(
    async (_outcome: ConnectOutcome) => {
      try {
        const next = await api.bootstrap();
        applyBootstrap(next);
        setBootError(null);
      } catch (error) {
        notify("err", `Ящик подключён, но список ящиков не обновился: ${errorText(error)}`);
      }
      void refreshOutbox();
    },
    [applyBootstrap, notify, refreshOutbox],
  );

  const handleRemoveAccount = useCallback(
    async (accountId: string) => {
      const next = await api.removeAccount(accountId);
      applyBootstrap(next);
      void refreshOutbox();
      return next;
    },
    [applyBootstrap, refreshOutbox],
  );

  // ----- Compose / send -----
  const openCompose = useCallback(
    (replyTo?: MessageDetail, mailto?: MailtoDraft) => {
      if (!boot || boot.accounts.length === 0) {
        notify("info", "Нет подключённых ящиков.");
        return;
      }
      if (replyTo) {
        const s = replyTo.summary;
        const base = s.subject.trim();
        const subject = /^re:/i.test(base) ? base : `Re: ${base || "без темы"}`;
        const references = [...replyTo.references];
        if (replyTo.message_id_header && !references.includes(replyTo.message_id_header)) {
          references.push(replyTo.message_id_header);
        }
        setCompose({
          accountId: s.account_id,
          // A letter with Reply-To (support forms, mailings) must be answered at that address.
          to: replyTo.reply_to?.email || s.from.email,
          cc: "",
          subject,
          body: "",
          inReplyTo: replyTo.message_id_header,
          references,
          mode: "reply",
        });
      } else if (mailto) {
        setCompose({
          accountId: accountFilter ?? boot.accounts[0].account.id,
          to: mailto.to,
          cc: mailto.cc,
          subject: mailto.subject,
          body: mailto.body,
          inReplyTo: null,
          references: [],
          mode: "new",
        });
      } else {
        setCompose({
          accountId: accountFilter ?? boot.accounts[0].account.id,
          to: "",
          cc: "",
          subject: "",
          body: "",
          inReplyTo: null,
          references: [],
          mode: "new",
        });
      }
      setComposeError(null);
      attachmentsRef.current = [];
      setComposeAttachments([]);
    },
    [accountFilter, boot, notify],
  );

  const openComposeRef = useRef(openCompose);
  openComposeRef.current = openCompose;

  const closeCompose = useCallback(() => {
    if (composing) return;
    composeRef.current = null;
    setCompose(null);
    setComposeError(null);
    attachmentsRef.current = [];
    setComposeAttachments([]);
    setAttaching(false);
  }, [composing]);

  // Drag-and-drop from Explorer: native Rust reads the files, then they join the open letter
  // (or a fresh one opens automatically). Listening to Tauri's webview drag-drop events covers
  // the whole window, not just the compose form, so dropping on the app always works.
  const handleDroppedPaths = useCallback(
    async (paths: string[]) => {
      if (paths.length === 0) return;
      let openedNow = false;
      if (!composeRef.current) {
        if (!bootRef.current || bootRef.current.accounts.length === 0) {
          notify("err", "Нет подключённых ящиков.");
          return;
        }
        openComposeRef.current();
        openedNow = true;
      }
      setAttaching(true);
      try {
        const files = await api.readLocalFiles(paths);
        if (!openedNow && !composeRef.current) return;
        appendAttachments(
          files.map((file) => ({
            id: newAttachmentId(),
            filename: file.name,
            mime: file.mime,
            size: file.size,
            dataBase64: file.dataBase64,
          })),
        );
      } catch (error) {
        notify("err", errorText(error));
      } finally {
        setAttaching(false);
      }
    },
    [appendAttachments, notify],
  );
  const handleDroppedPathsRef = useRef(handleDroppedPaths);
  handleDroppedPathsRef.current = handleDroppedPaths;

  useEffect(() => {
    if (isAndroid) return;
    let disposed = false;
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        const payload = event.payload;
        if (payload.type === "enter" || payload.type === "over") {
          setDragActive(true);
        } else if (payload.type === "leave") {
          setDragActive(false);
        } else if (payload.type === "drop") {
          setDragActive(false);
          const paths = payload.paths ?? [];
          if (paths.length > 0) void handleDroppedPathsRef.current(paths);
        }
      })
      .then((off) => {
        if (disposed) off();
        else unlisten = off;
      })
      .catch(() => {
        /* not running inside Tauri (browser preview) */
      });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  // ----- Android system back: close settings, then compose, then reader, then leave the app -----
  const composingRef = useRef(composing);
  composingRef.current = composing;
  const clearSelectionRef = useRef(clearSelection);
  clearSelectionRef.current = clearSelection;
  useEffect(() => {
    if (!isAndroid) return;
    let disposed = false;
    let unregister: (() => void) | undefined;
    onBackButtonPress(() => {
      // Open popovers (folder menu, accent palette) close first.
      if (!window.dispatchEvent(new CustomEvent("wbs:back", { cancelable: true }))) return;
      if (tabRef.current !== "mail") {
        setTab("mail");
        return;
      }
      if (composeRef.current) {
        if (!composingRef.current) {
          composeRef.current = null;
          setCompose(null);
          setComposeError(null);
          attachmentsRef.current = [];
          setComposeAttachments([]);
        }
        return;
      }
      if (selectedRef.current) {
        clearSelectionRef.current();
        return;
      }
      void exit(0).catch(() => {});
    })
      .then((listener) => {
        if (disposed) void listener.unregister();
        else unregister = () => void listener.unregister();
      })
      .catch(() => {
        /* not running under Tauri (browser preview) */
      });
    return () => {
      disposed = true;
      unregister?.();
    };
  }, []);

  const sendMail = useCallback(
    async (accountId: string, draft: SendDraft) => {
      setComposing(true);
      setComposeError(null);
      try {
        const receipt = await api.sendMail(accountId, draft);
        composeRef.current = null;
        setCompose(null);
        attachmentsRef.current = [];
        setComposeAttachments([]);
        notify(
          "ok",
          receipt.queued
            ? "Сервер недоступен — письмо сохранено в «Исходящие» и уйдёт при связи"
            : `Письмо отправлено${receipt.accepted.length ? ` · ${receipt.accepted.join(", ")}` : ""}`,
        );
        await refreshAfterAction();
      } catch (error) {
        setComposeError(errorText(error));
      } finally {
        setComposing(false);
      }
    },
    [notify, refreshAfterAction],
  );

  /**
   * Handles a link from a letter: http(s) opens in the system browser (never inside the app),
   * mailto: pre-fills a new letter to that address in the built-in compose form.
   */
  const onExternalLink = useCallback(
    (href: string) => {
      const url = href.trim();
      if (/^mailto:/i.test(url)) {
        const draft = parseMailto(url);
        if (draft) {
          openCompose(undefined, draft);
          return;
        }
        notify("info", `Ссылка из письма не открыта: ${url}`);
        return;
      }
      if (!/^https?:\/\//i.test(url)) {
        notify("info", `Ссылка из письма не открыта: ${url}`);
        return;
      }
      void openExternalUrl(url).catch((error) => {
        notify("err", `Не удалось открыть ссылку: ${errorText(error)}`);
      });
    },
    [notify, openCompose],
  );

  // ----- Splash / bootstrap error -----
  if (!boot || !prefsReady) {
    return (
      <div className="app">
        <div className="aurora" aria-hidden="true">
          <span className="orb orb-a" />
          <span className="orb orb-b" />
          <span className="orb orb-c" />
        </div>
        <div className="splash">
          <LogoMark size={72} variant={logo} />
          <h1>WBS Mail</h1>
          {bootError ? (
            <>
              <p className="splash-error" role="alert">
                Не удалось запустить движок: {bootError}
              </p>
              <button type="button" className="btn primary" onClick={() => void initialLoad()}>
                <Icon name="refresh" size={16} />
                <span>Повторить</span>
              </button>
            </>
          ) : (
            <p className="splash-note">
              <Icon name="spinner" size={16} className="spin" />
              Запускаем почтовый движок…
            </p>
          )}
        </div>
      </div>
    );
  }

  // First launch after installation: accept the terms, privacy policy and license before the app
  // opens. Shown once — like WBS Kit, later app updates do not ask for the documents again.
  if (!legalAccepted) {
    return (
      <Acceptance
        version={boot.version}
        logo={logo}
        onAccept={acceptLegal}
      />
    );
  }

  const totalUnread = boot.accounts.reduce((sum, item) => sum + item.unread, 0);
  const readerBusy = detailLoading;
  // Account filters and provider labels appear only once the user has connected mailboxes.
  const hasAccounts = boot.accounts.length > 0;
  const showAccounts = hasAccounts;

  const overlayOpen = Boolean(
    compose ||
      connectOpen ||
      (updateOpen && updateInfo?.available) ||
      afterUpdateVersion ||
      dragActive,
  );

  return (
    <div
      className={`app-bg hub-root${overlayOpen ? " has-overlay" : ""}${tab === "mail" && selected && detail ? " reader-active" : ""}`}
    >
      {snow && !isAndroid && (
        <div className="snow-layer" aria-hidden="true">
          <i />
          <i />
          <i />
        </div>
      )}

      <TitleBar subtitle="единый ящик" logo={logo} />

      <div className="hub-body">
        <Rail
          logo={logo}
          tab={tab}
          role={role}
          onSelectRole={handleRoleChange}
          onTabChange={handleTabChange}
          onCompose={() => openCompose()}
          unreadInbox={totalUnread}
          hasWhatsNew={whatsNewSeen !== boot.version}
          hasUpdate={Boolean(updateInfo?.available)}
          overlayOpen={overlayOpen}
          readerOpen={tab === "mail" && Boolean(selected)}
        />

        <main
          ref={contentRef}
          className={`content${tab === "mail" ? " content--mail" : ""}`}
        >
          {tab === "mail" && (
            <div className="mail-page">
              {updateInfo?.available && (
                <button
                  type="button"
                  className="upd-strip glass"
                  onClick={() => setUpdateOpen(true)}
                >
                  <span className="upd-ico">
                    <Icon name="download" size={17} />
                  </span>
                  <span className="upd-txt">
                    <b>Доступно обновление {updateInfo.version}</b>
                    <small>
                      Установлена {updateInfo.current_version} · нажмите, чтобы открыть окно
                      обновления
                    </small>
                  </span>
                  <Icon name="chevron-right" size={16} className="upd-arrow" />
                </button>
              )}

              <div
                className={`workspace ${selected ? "reader-open" : ""} ${hasAccounts ? "" : "is-welcome"}`}
              >
                <TopBar
                  accounts={boot.accounts}
                  totalUnread={totalUnread}
                  accountFilter={accountFilter}
                  onAccountFilter={setAccountFilter}
                  syncing={syncing}
                  onSync={() => void syncAll()}
                  outboxCount={outboxCount}
                  version={boot.version}
                  now={now}
                  onConnect={openConnect}
                  realSupported={boot.real_accounts_supported}
                  supportNote={boot.real_accounts_note}
                />

                {hasAccounts ? (
                  <>
                    <MessageList
                      role={role}
                      onRoleChange={handleRoleChange}
                      page={page}
                      loading={loading}
                      loadingMore={loadingMore}
                      error={listError}
                      selectedId={selected?.id ?? null}
                      filter={filter}
                      onFilterChange={setFilter}
                      search={searchInput}
                      onSearchChange={setSearchInput}
                      collapseThreads={collapseThreads}
                      onToggleCollapse={() => setCollapseThreads((value) => !value)}
                      onSelect={(message) => void selectMessage(message)}
                      onToggleStar={(message) => void toggleStar(message)}
                      onBulkAction={(action, messages) => bulkAction(action, messages)}
                      onLoadMore={() => void loadMore()}
                      accounts={boot.accounts}
                      accountFilter={accountFilter}
                      onAccountFilter={setAccountFilter}
                      showAccounts={showAccounts}
                      now={now}
                      notifPermission={notifPermission}
                      onFixNotifications={fixNotifications}
                    />

                    {detailError && !detail && !detailLoading && (
                      <section className="panel reader" aria-label="Просмотр письма">
                        <div className="reader-empty">
                          <span className="empty-orb big">
                            <Icon name="alert" size={30} />
                          </span>
                          <h2>Не удалось открыть письмо</h2>
                          <p>{detailError}</p>
                          <button type="button" className="btn ghost" onClick={clearSelection}>
                            <span>Закрыть</span>
                          </button>
                        </div>
                      </section>
                    )}

                    {!(detailError && !detail && !detailLoading) && (
                      <Reader
                        detail={detail}
                        loading={readerBusy}
                        showAccounts={showAccounts}
                        onBack={clearSelection}
                        onReply={() => detail && openCompose(detail)}
                        onToggleStar={() => detail && void toggleStar(detail.summary)}
                        onToggleSeen={() => detail && void toggleSeen(detail.summary)}
                        onArchive={() => detail && void archiveMessage(detail.summary)}
                        onTrash={() => detail && void trashMessage(detail.summary)}
                        onExternalLink={onExternalLink}
                        translateProvider={translateProvider}
                        translateAuto={translateAuto}
                        translateWarned={translateWarned}
                        onTranslateWarned={changeTranslateWarned}
                      />
                    )}
                  </>
                ) : (
                  // Empty profile: «Отправленные», «Архив» and the other folders from «Ещё»
                  // show their own empty state instead of the inbox welcome.
                  <Welcome
                    logo={logo}
                    supported={boot.real_accounts_supported}
                    supportNote={boot.real_accounts_note}
                    onConnect={openConnect}
                    folder={role !== "inbox" ? roleLabel(role) : null}
                  />
                )}
              </div>
            </div>
          )}

          {tab === "whatsnew" && (
            <WhatsNew version={boot.version} hasUnseen={whatsNewUnseen} />
          )}

          {tab === "settings" && (
            <Settings
              theme={theme}
              accent={accent}
              logo={logo}
              snow={snow}
              wbsglass={wbsglass}
              onThemeChange={setTheme}
              onAccentChange={setAccent}
              onLogoChange={setLogo}
              onSnowChange={changeSnow}
              onWbsGlassPreview={previewWbsGlass}
              onWbsGlassCommit={commitWbsGlass}
              notificationsOn={notificationsOn}
              onNotificationsChange={changeNotifications}
              minimizeToTray={minimizeToTray}
              onMinimizeToTrayChange={changeMinimizeToTray}
              notifPermission={notifPermission}
              onFixNotifications={fixNotifications}
              onNotify={notify}
              section={settingsSection}
              onSectionChange={setSettingsSection}
              accounts={boot.accounts}
              realSupported={boot.real_accounts_supported}
              supportNote={boot.real_accounts_note}
              onConnect={openConnectFromSettings}
              onRemoveAccount={handleRemoveAccount}
              translateProvider={translateProvider}
              onTranslateProviderChange={changeTranslateProvider}
              translateAuto={translateAuto}
              onTranslateAutoChange={changeTranslateAuto}
              translateFolderId={translateFolderId}
              onTranslateFolderChange={changeTranslateFolder}
              translateWarned={translateWarned}
              onTranslateWarnedChange={changeTranslateWarned}
            />
          )}

          {tab === "about" && (
            <About
              version={boot.version}
              logo={logo}
              accounts={boot.accounts}
              updateInfo={updateInfo}
              checkingUpdate={checkingUpdate}
              updateCheck={updateCheck}
              onCheckUpdates={() => void checkUpdates(true)}
              onOpenUpdateDialog={() => setUpdateOpen(true)}
              onOpenReleases={() => void openReleases()}
              onOpenAllReleases={() => void openAllReleases()}
            />
          )}
        </main>
      </div>

      {toast && (
        <div className={`toast ${toast.kind}`} role="status" aria-live="polite">
          <Icon
            name={toast.kind === "ok" ? "check" : toast.kind === "err" ? "alert" : "mail"}
            size={16}
          />
          <span>{toast.text}</span>
        </div>
      )}

      {compose && (
        <Compose
          accounts={boot.accounts}
          seed={compose}
          sending={composing}
          error={composeError}
          attachments={composeAttachments}
          attaching={attaching}
          onAttachFiles={(files) => void onAttachFiles(files)}
          onRemoveAttachment={removeAttachment}
          onClose={closeCompose}
          onSend={(accountId, draft) => void sendMail(accountId, draft)}
        />
      )}

      {connectOpen && (
        <ConnectWizard
          supported={boot.real_accounts_supported}
          supportNote={boot.real_accounts_note}
          onClose={closeConnect}
          onConnected={handleConnected}
        />
      )}

      {updateOpen && updateInfo && updateInfo.available && (
        <UpdateDialog
          info={updateInfo}
          phase={updatePhase}
          progress={updateProgress}
          error={updateError}
          hint={updateHint}
          isAndroid={isAndroid}
          onDownload={() => void downloadUpdate()}
          onInstall={() => void installUpdate()}
          onOpenReleasePage={() => void openReleases()}
          onClose={closeUpdateDialog}
        />
      )}

      {afterUpdateVersion && (
        <AfterUpdateDialog
          version={afterUpdateVersion}
          onClose={() => setAfterUpdateVersion(null)}
          onOpenWhatsNew={() => {
            setAfterUpdateVersion(null);
            openWhatsNew(true);
          }}
        />
      )}

      {dragActive && !isAndroid && (
        <div className="drop-overlay" role="status" aria-live="polite">
          <div className="drop-card panel">
            <span className="drop-icon">
              <Icon name="paperclip" size={26} />
            </span>
            <strong>Отпустите файлы, чтобы прикрепить их к письму</strong>
            <span className="drop-sub">
              {compose
                ? "Файлы добавятся к текущему письму"
                : "Откроем новое письмо с этими файлами"}
              {" · "}до 25 МБ на файл
            </span>
          </div>
        </div>
      )}
    </div>
  );
}
