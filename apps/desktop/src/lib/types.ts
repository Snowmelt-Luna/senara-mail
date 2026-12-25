export type TlsSetting = "implicit" | "starttls" | "none";

export interface Account {
  id: number;
  email: string;
  displayName: string;
  provider: string;
  imapHost: string;
  imapPort: number;
  imapTls: TlsSetting;
  smtpHost: string;
  smtpPort: number;
  smtpTls: TlsSetting;
  username: string;
  /** `password` (password / authorisation code / app password) or `oauth2`. */
  authKind: "password" | "oauth2";
  /** OAuth provider id (`google` / `microsoft`) for `oauth2` accounts. */
  oauthProvider: string | null;
  createdAt: number;
  updatedAt: number;
}

/** A sign-in provider offered by the browser OAuth flow. */
export interface OAuthProviderInfo {
  id: string;
  label: string;
  descriptionZh: string;
  descriptionEn: string;
  /** Whether a built-in or user-supplied client id is available. */
  configured: boolean;
}

/** OAuth application credentials (settings → OAuth applications). */
export interface OAuthConfig {
  googleClientId: string;
  googleClientSecret: string;
  microsoftClientId: string;
  builtinGoogle: boolean;
  builtinMicrosoft: boolean;
  googleReady: boolean;
  microsoftReady: boolean;
}

export interface OAuthConfigInput {
  googleClientId: string;
  googleClientSecret: string;
  microsoftClientId: string;
}

export interface Folder {
  id: number;
  accountId: number;
  name: string;
  rawName: string;
  delimiter: string | null;
  role: string | null;
  selectable: boolean;
  uidValidity: number | null;
  lastSyncedUid: number;
}

export interface Message {
  id: number;
  accountId: number;
  folderId: number;
  uid: number;
  messageId: string | null;
  inReplyTo: string | null;
  references: string | null;
  threadId: number | null;
  subject: string;
  fromName: string;
  fromAddr: string;
  toAddrs: string[];
  ccAddrs: string[];
  dateTs: number;
  internalDate: number;
  size: number;
  snippet: string;
  hasAttachments: boolean;
  isRead: boolean;
  isStarred: boolean;
  isAnswered: boolean;
  isDraft: boolean;
  isDeleted: boolean;
  flags: string[];
  bodyFetched: boolean;
}

export interface MessageBody {
  messageId: number;
  textPlain: string | null;
  htmlRaw: string | null;
  htmlClean: string | null;
  fetchedAt: number | null;
}

export interface Attachment {
  id: number;
  messageId: number;
  filename: string;
  contentType: string;
  size: number;
  sha256: string;
  contentId: string | null;
  isInline: boolean;
}

export interface AttachmentData {
  contentType: string;
  dataBase64: string;
}

export type SyncPhase =
  | "connecting"
  | "syncing"
  | "idle"
  | "offline"
  | "error"
  | "stopped";

export interface SyncStateEvent {
  accountId: number;
  state: SyncPhase;
  folder: string | null;
  message: string | null;
}

export interface MailUpdatedEvent {
  accountId: number;
  folderId: number;
  newMessages: number;
}

export interface FolderUnread {
  folderId: number;
  accountId: number;
  unread: number;
}

export interface UnreadSummary {
  total: number;
  folders: FolderUnread[];
}

export interface AccountInput {
  email: string;
  displayName: string;
  provider: string;
  imapHost: string;
  imapPort: number;
  imapTls: TlsSetting;
  smtpHost: string;
  smtpPort: number;
  smtpTls: TlsSetting;
  username: string;
  password: string;
}

export interface ProviderPreset {
  id: string;
  labelZh: string;
  labelEn: string;
  imapHost: string;
  imapPort: number;
  imapTls: TlsSetting;
  smtpHost: string;
  smtpPort: number;
  smtpTls: TlsSetting;
  authNoteZh: string;
  authNoteEn: string;
  /** Web page where the user generates an authorisation code / app password. */
  authHelpUrl: string;
}

export interface FlagPatch {
  isRead?: boolean;
  isStarred?: boolean;
  isAnswered?: boolean;
  isDeleted?: boolean;
}

/** Attachment payload for outgoing mail (base64 so IPC stays JSON-safe). */
export interface RuleCondition {
  fromContains?: string | null;
  fromDomain?: string | null;
  subjectContains?: string | null;
  hasAttachment?: boolean | null;
  isUnread?: boolean | null;
}

export interface RuleAction {
  markRead?: boolean;
  star?: boolean;
  delete?: boolean;
  moveToFolderId?: number | null;
}

export interface Rule {
  id: number;
  accountId: number | null;
  name: string;
  enabled: boolean;
  condition: RuleCondition;
  action: RuleAction;
  createdAt: number;
}

export interface NewRule {
  accountId: number | null;
  name: string;
  enabled: boolean;
  condition: RuleCondition;
  action: RuleAction;
}

export interface OutgoingAttachmentInput {
  filename: string;
  contentType: string;
  dataBase64: string;
}

/** Compose result handed to `send_message` / `save_draft`. */
export interface SavedSearch {
  id: number;
  name: string;
  query: string;
  createdAt: number;
}

export type ShortcutAction =
  | "next"
  | "prev"
  | "compose"
  | "reply"
  | "replyAll"
  | "forward"
  | "star"
  | "search";

export type ShortcutMap = Record<ShortcutAction, string>;

export interface ExportResult {
  filename: string;
  mime: string;
  dataBase64: string;
}

export interface Signature {
  id: string;
  name: string;
  text: string;
}

export interface MessageTemplate {
  id: string;
  name: string;
  subject: string;
  body: string;
}

export interface ComposeSettings {
  signatures: Signature[];
  templates: MessageTemplate[];
  defaultSignatureId?: string | null;
  undoSeconds: number;
}

export interface SendResult {
  queuedId: number | null;
  undoSeconds: number;
}

export interface OutgoingInput {
  accountId: number;
  fromName: string;
  to: string[];
  cc: string[];
  bcc: string[];
  subject: string;
  textBody: string;
  htmlBody: string | null;
  inReplyTo: string | null;
  references: string | null;
  attachments: OutgoingAttachmentInput[];
  scheduleAt?: number | null;
}
