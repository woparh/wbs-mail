// Thin typed wrappers over Tauri commands. Every command maps 1:1 to a method of the
// Rust `Engine`; nothing is cached here, the SQLite store remains the single source of truth.

import { invoke } from "@tauri-apps/api/core";
import type { MailNotificationPayload } from "./platform";
import type {
  AccountSync,
  AppLogoPayload,
  AutostartState,
  Bootstrap,
  InlineImage,
  ConnectOutcome,
  ConnectPasswordRequest,
  FlushOutboxReport,
  InboxPage,
  LocalAttachment,
  MessageDetail,
  OAuthFlowStatus,
  OAuthStart,
  OutboxItem,
  ProviderKind,
  ProviderPreset,
  SendDraft,
  SendReceipt,
  TranslateResult,
  TranslateSettings,
  UiPrefs,
  UnifiedQuery,
  UpdateInfo,
} from "./types";

export const api = {
  bootstrap: () => invoke<Bootstrap>("get_bootstrap"),

  listInbox: (query: UnifiedQuery) => invoke<InboxPage>("list_inbox", { query }),

  openMessage: (id: number) => invoke<MessageDetail | null>("open_message", { id }),

  /** Inline `cid:` pictures of a message as data URLs (stored image attachments only). */
  loadInlineImages: (messageId: number) =>
    invoke<InlineImage[]>("load_inline_images", { messageId }),

  /** Downloads one remote picture through the native side (SSRF-checked) as a data URL. */
  fetchRemoteImage: (url: string) => invoke<string>("fetch_remote_image", { url }),

  /** Applies the selected logo to the native window icon and the Windows notification icon. */
  setAppLogo: (payload: AppLogoPayload) => invoke<void>("set_app_logo", { payload }),

  setSeen: (id: number, mailboxId: string, seen: boolean) =>
    invoke<void>("set_seen", { id, mailboxId, seen }),

  setFlagged: (id: number, mailboxId: string, flagged: boolean) =>
    invoke<void>("set_flagged", { id, mailboxId, flagged }),

  markAnswered: (id: number, mailboxId: string, answered: boolean) =>
    invoke<void>("mark_answered", { id, mailboxId, answered }),

  archive: (id: number, mailboxId: string) =>
    invoke<void>("archive_message", { id, mailboxId }),

  trash: (id: number, mailboxId: string) => invoke<void>("trash_message", { id, mailboxId }),

  deleteForever: (id: number, mailboxId: string) =>
    invoke<void>("delete_forever", { id, mailboxId }),

  syncAll: () => invoke<AccountSync[]>("sync_all"),

  /** Shows a real desktop system notification (Windows toast) for a freshly arrived letter. */
  notifyIncomingMail: (payload: MailNotificationPayload) =>
    invoke<void>("notify_incoming_mail", { payload }),

  sendMail: (accountId: string, draft: SendDraft) =>
    invoke<SendReceipt>("send_mail", { accountId, draft }),

  listOutbox: (accountId: string | null = null) =>
    invoke<OutboxItem[]>("list_outbox", { accountId }),

  flushOutbox: (accountId: string | null = null) =>
    invoke<FlushOutboxReport>("flush_outbox", { accountId }),

  /** Reads files dropped onto the window from Explorer (base64 payloads, limits enforced natively). */
  readLocalFiles: (paths: string[]) => invoke<LocalAttachment[]>("read_local_files", { paths }),

  /** Windows per-user sign-in launch switch stored in HKCU\...\Run. */
  getAutostart: () => invoke<AutostartState>("get_autostart"),

  setAutostart: (enabled: boolean) => invoke<AutostartState>("set_autostart", { enabled }),

  /** Re-tints the native acrylic backdrop for the theme, or clears it while WBSGlass is on. */
  setGlassTint: (theme: string, wbsglass: boolean) =>
    invoke<void>("set_glass_tint", { theme, wbsglass }),

  /** Whether the close button hides the window to the system tray (desktop only). */
  setTrayBehavior: (enabled: boolean) => invoke<void>("set_tray_behavior", { enabled }),

  /** Tells Rust the main web view registered its listeners; releases queued toast taps. */
  mainReady: () => invoke<void>("main_ready"),

  /** Opens the Windows system notification settings page. */
  openNotificationSettings: () => invoke<void>("open_notification_settings"),

  /** Provider presets for the connection wizard, including OAuth readiness (never secrets). */
  listProviderPresets: () => invoke<ProviderPreset[]>("list_provider_presets"),

  /** Tests IMAP login, saves the account (secret in Credential Manager) and runs first sync. */
  connectAccountPassword: (request: ConnectPasswordRequest) =>
    invoke<ConnectOutcome>("connect_account_password", { request }),

  /** Removes a real account with its local cache and secret; returns the updated bootstrap. */
  removeAccount: (accountId: string) => invoke<Bootstrap>("remove_account", { accountId }),

  /** Starts OAuth 2.0 + PKCE and opens the system browser; the result is polled via oauthStatus. */
  oauthStart: (provider: ProviderKind, email: string, displayName: string) =>
    invoke<OAuthStart>("oauth_start", { provider, email, displayName }),

  oauthStatus: (flowId: string) => invoke<OAuthFlowStatus>("oauth_status", { flowId }),

  /** Reopens the same authorization URL if the browser tab was closed. */
  oauthReopen: (flowId: string) => invoke<void>("oauth_reopen", { flowId }),

  oauthCancel: (flowId: string) => invoke<void>("oauth_cancel", { flowId }),

  /** Opens an allow-listed GitHub / WBS page in the system browser (desktop). */
  openExternalLink: (url: string) => invoke<void>("open_external_link", { url }),

  /** Checks GitHub Releases for a new build (signed installer on Windows, APK on Android). */
  checkForUpdate: () => invoke<UpdateInfo>("check_for_update"),

  /** Downloads and verifies the update (Windows installer / Android APK), keeping it ready to install. */
  downloadUpdate: () => invoke<void>("download_update"),

  /** Installs the already downloaded and verified update. On Windows the app exits to the installer;
   *  on Android returns `"installer"` (system installer shown) or `"settings"` (install permission
   *  screen opened; the installer resumes when the user returns). */
  installDownloadedUpdate: () => invoke<string>("install_downloaded_update"),

  /** Loads durable UI preferences from app data (survives WebView profile resets). */
  loadUiPrefs: () => invoke<UiPrefs>("load_ui_prefs"),

  /** Saves durable UI preferences atomically to app data. */
  saveUiPrefs: (prefs: UiPrefs) => invoke<void>("save_ui_prefs", { prefs }),

  /** Translates letter text and subject with the selected provider (free Google by default). */
  translateText: (text: string, target = "ru") =>
    invoke<TranslateResult>("translate_text", { text, target }),

  /** Saved translation provider/folder and whether a key is stored (never the key). */
  getTranslateSettings: () => invoke<TranslateSettings>("get_translate_settings"),

  /** Stores the translation API key in the platform secret store; returns whether a key is stored. */
  setTranslateKey: (key: string) => invoke<boolean>("set_translate_key", { key }),

  /** Removes the translation API key from the platform secret store. */
  clearTranslateKey: () => invoke<void>("clear_translate_key"),
};

/** Tauri prefixes command errors as plain strings; normalize anything to a readable message. */
export function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}
