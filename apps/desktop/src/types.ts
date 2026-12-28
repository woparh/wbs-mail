// Wire types mirroring the Rust structs from `wbs-mail-domain`, `wbs-mail-store` and
// `wbs-mail-sync`. Field names are snake_case because that is how serde serializes them.

export type FolderRole =
  | "inbox"
  | "sent"
  | "drafts"
  | "trash"
  | "junk"
  | "archive"
  | "all"
  | "flagged"
  | "other";

export type ProviderKind =
  | "gmail"
  | "yandex"
  | "vk_mail"
  | "outlook"
  | "icloud"
  | "yahoo"
  | "custom";

export type AuthKind = "app_password" | "oauth2";

export type OAuthProviderKind = "google" | "yandex" | "vk_mail" | "microsoft";

export type ConnectionSecurity = "tls" | "start_tls";

export interface ServerConfig {
  host: string;
  port: number;
  security: ConnectionSecurity;
}

/** Provider preset from `mail-domain` plus environment readiness for its OAuth client. */
export interface ProviderPreset {
  kind: ProviderKind;
  label: string;
  domains: string[];
  imap: ServerConfig;
  smtp: ServerConfig;
  auth_modes: AuthKind[];
  imap_login_full_email: boolean;
  smtp_login_full_email: boolean;
  notes_ru: string;
  oauth_provider: OAuthProviderKind | null;
  color: string;
  oauth_ready: boolean;
  oauth_env: string | null;
}

export interface Address {
  name: string | null;
  email: string;
}

export interface MessageFlags {
  seen: boolean;
  flagged: boolean;
  answered: boolean;
  draft: boolean;
  deleted: boolean;
  forwarded: boolean;
}

export interface AttachmentMeta {
  id: number;
  filename: string;
  mime: string;
  size_bytes: number;
  content_id: string | null;
  is_inline: boolean;
}

export interface Account {
  id: string;
  email: string;
  display_name: string;
  provider: ProviderKind;
  color: string;
  imap: ServerConfig;
  smtp: ServerConfig;
  username: string;
  smtp_username: string | null;
  auth_kind: AuthKind;
  created_at: string;
}

export interface AccountOverview {
  account: Account;
  unread: number;
  total: number;
  last_synced_at: string | null;
}

export interface MessageSummary {
  id: number;
  thread_id: string | null;
  account_id: string;
  account_email: string;
  account_name: string;
  account_color: string;
  provider: ProviderKind;
  mailbox_id: string;
  mailbox_name: string;
  mailbox_role: FolderRole;
  uid: number;
  uidvalidity: number;
  subject: string;
  from: Address;
  to: Address[];
  snippet: string;
  date: string;
  flags: MessageFlags;
  has_attachments: boolean;
  attachment_count: number;
  size_bytes: number;
  has_body: boolean;
  thread_count: number;
  thread_unread: number;
}

export interface MessageDetail {
  summary: MessageSummary;
  message_id_header: string | null;
  in_reply_to: string | null;
  references: string[];
  cc: Address[];
  bcc: Address[];
  reply_to: Address | null;
  body_text: string;
  body_html: string | null;
  attachments: AttachmentMeta[];
  has_body: boolean;
}

export interface InboxPage {
  items: MessageSummary[];
  next_cursor: string | null;
  total: number;
}

export interface UnifiedQuery {
  role: FolderRole;
  account_ids: string[];
  mailbox_id: string | null;
  unread_only: boolean;
  flagged_only: boolean;
  has_attachments_only: boolean;
  search: string | null;
  collapse_threads: boolean;
  limit: number;
  cursor: string | null;
}

export interface Bootstrap {
  accounts: AccountOverview[];
  version: string;
  real_accounts_supported: boolean;
  real_accounts_note: string | null;
}

export interface CustomServerInput {
  imap_host: string;
  imap_port: number;
  imap_security: ConnectionSecurity;
  smtp_host: string;
  smtp_port: number;
  smtp_security: ConnectionSecurity;
}

export interface ConnectPasswordRequest {
  provider: ProviderKind;
  email: string;
  display_name: string;
  password: string;
  custom: CustomServerInput | null;
}

/** Result of a successful connection test + first sync (Rust `ConnectOutcome`). */
export interface ConnectOutcome {
  account: Account;
  report: SyncReport;
  warning: string | null;
}

export interface OAuthStart {
  flow_id: string;
  redirect_uri: string;
  browser_opened: boolean;
}

export type OAuthFlowState = "waiting" | "connected" | "failed" | "cancelled";

export interface OAuthFlowStatus {
  flow_id: string;
  state: OAuthFlowState;
  email: string;
  provider: ProviderKind;
  redirect_uri: string;
  message: string | null;
  outcome: ConnectOutcome | null;
}

/** Concise metadata of a freshly arrived unread Inbox message (Rust `ArrivalNotice`). */
export interface ArrivalNotice {
  message_id: number;
  account_id: string;
  account_email: string;
  account_name: string;
  account_color: string;
  mailbox_id: string;
  from_name: string;
  from_email: string;
  subject: string;
  snippet: string;
  has_attachments: boolean;
}

export interface SyncReport {
  account_id: string;
  mailboxes_synced: number;
  new_messages: number;
  flags_updated: number;
  removed_messages: number;
  pending_applied: number;
  pending_failed: number;
  errors: string[];
  synced_at: string | null;
  new_arrivals: ArrivalNotice[];
}

export interface AccountSync {
  account_id: string;
  ok: boolean;
  report: SyncReport | null;
  error: string | null;
}

export interface SendReceipt {
  message_id_header: string;
  accepted: string[];
  queued: boolean;
}

/** Outgoing attachment as sent to the Rust `send_mail` command (base64 payload). */
export interface OutgoingAttachmentPayload {
  filename: string;
  mime: string;
  data_base64: string;
}

/** Attachment held in the compose form before the letter is sent. */
export interface PendingAttachment {
  id: string;
  filename: string;
  mime: string;
  size: number;
  dataBase64: string;
}

/** File read by the Rust drag-and-drop helper. */
export interface LocalAttachment {
  name: string;
  mime: string;
  size: number;
  dataBase64: string;
}

export interface AutostartState {
  supported: boolean;
  enabled: boolean;
  command: string | null;
}

export interface SendDraft {
  to: Address[];
  cc: Address[];
  bcc: Address[];
  subject: string;
  body_text: string;
  body_html: string | null;
  attachments: OutgoingAttachmentPayload[];
  in_reply_to: string | null;
  references: string[];
}

export interface OutboxItem {
  id: number;
  account_id: string;
  from_addr: string;
  to_addrs: string[];
  cc_addrs: string[];
  bcc_addrs: string[];
  subject: string;
  body_preview: string;
  status: string;
  attempts: number;
  last_error: string | null;
  created_at: string;
}

export interface FlushOutboxReport {
  sent: number;
  failed: number;
  remaining: number;
}

export interface SyncErrorEvent {
  account_id: string;
  message: string;
}

/** Result of checking GitHub Releases for a signed Windows update. */
export interface UpdateInfo {
  available: boolean;
  current_version: string;
  version: string | null;
  notes: string | null;
  date: string | null;
}

/** Progressive phases of the updater, mirroring WBS Kit (Windows installer and Android APK). */
export type UpdatePhase = "idle" | "downloading" | "verifying" | "ready" | "installing" | "error";

/** Progress event emitted by the updater while downloading/verifying/installing. */
export interface UpdateProgress {
  phase: "downloading" | "verifying" | "installing";
  downloaded: number;
  total: number | null;
}

/** Inline image attachment data referenced from HTML as `cid:`. */
export interface InlineImage {
  content_id: string;
  filename: string;
  mime: string;
  data_url: string;
}

/** Rasterized logo sent to the native side for the window and notification icons. */
export interface AppLogoPayload {
  rgbaBase64: string;
  pngBase64: string;
  width: number;
  height: number;
}

/** WBSGlass glass-mode parameters, ported from WBS Kit (`ui.wbsglass`). */
export interface WbsGlassPrefs {
  on: boolean;
  frost: number;
  tint: number;
  refract: number;
  sat: number;
  surface: number;
  flat: boolean;
  freeze: boolean;
}

/** Durable UI preferences stored in app data next to the mailbox database. */
export interface UiPrefs {
  theme?: string | null;
  accent?: string | null;
  logo?: string | null;
  legal_accepted?: string | null;
  whats_new_seen?: string | null;
  last_run_version?: string | null;
  /** Falling snow on the hub background; enabled by default and absent in older profiles. */
  snow?: boolean | null;
  /** WBSGlass glass mode; disabled by default, like WBS Kit. */
  wbsglass?: Partial<WbsGlassPrefs> | null;
  /** Legacy HyperGlass key from the first build; migrated to `wbsglass` by Rust. */
  hyperglass?: Partial<WbsGlassPrefs> | null;
  /** Hide the window to the tray on close; enabled by default and absent in older profiles. */
  minimize_to_tray?: boolean | null;
  /** Show system notifications about new mail; enabled by default. */
  notifications?: boolean | null;
  /** Translation service: google_free (default), google_cloud, yandex_cloud, deepl. */
  translate_provider?: TranslateProviderId | null;
  /** Translate letters automatically when opened; absent keeps it off. */
  translate_auto?: boolean | null;
  /** Yandex Cloud folder id (not a secret) used by the yandex_cloud provider. */
  translate_folder_id?: string | null;
  /** The user chose not to see the third-party translation warning again. */
  translate_warned?: boolean | null;
}

export type TranslateProviderId = "google_free" | "google_cloud" | "yandex_cloud" | "deepl";

/** Result of `translate_text` (text and subject translated together). */
export interface TranslateResult {
  translated: string;
  detected: string | null;
  provider: string;
  already_target: boolean;
}

/** Saved translation settings; the API key itself never leaves the platform secret store. */
export interface TranslateSettings {
  provider: TranslateProviderId;
  folder_id: string | null;
  has_key: boolean;
}

/** Roles shown in the navigation rail. */
export const NAV_ROLES: FolderRole[] = [
  "inbox",
  "flagged",
  "sent",
  "drafts",
  "archive",
  "junk",
  "trash",
];
