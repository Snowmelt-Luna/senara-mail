/**
 * In-memory demo backend used when the UI runs outside Tauri (plain `pnpm dev`
 * or browser preview). It mirrors the Rust commands closely enough to exercise
 * every screen: accounts, folders, ~40 messages, bodies, attachments and
 * simple full-text search.
 */

import type {
  Account,
  AccountInput,
  Attachment,
  AttachmentData,
  ComposeSettings,
  ExportResult,
  FlagPatch,
  Folder,
  FolderUnread,
  Message,
  MessageBody,
  NewRule,
  OAuthConfig,
  OAuthConfigInput,
  OAuthProviderInfo,
  OutgoingInput,
  ProviderPreset,
  Rule,
  SavedSearch,
  SendResult,
  ShortcutMap,
} from "./types";
import { parseSearchQuery } from "./query";

const PRESETS: ProviderPreset[] = [
  {
    id: "qq",
    labelZh: "QQ 邮箱",
    labelEn: "QQ Mail",
    imapHost: "imap.qq.com",
    imapPort: 993,
    imapTls: "implicit",
    smtpHost: "smtp.qq.com",
    smtpPort: 465,
    smtpTls: "implicit",
    authNoteZh: "QQ 邮箱需在网页版设置中开启 IMAP 并生成授权码，密码处填写授权码。",
    authNoteEn: "Enable IMAP in QQ Mail settings and use an authorisation code as the password.",
    authHelpUrl: "https://help.mail.qq.com/detail/106/985",
  },
  {
    id: "net163",
    labelZh: "网易 163 邮箱",
    labelEn: "NetEase 163",
    imapHost: "imap.163.com",
    imapPort: 993,
    imapTls: "implicit",
    smtpHost: "smtp.163.com",
    smtpPort: 465,
    smtpTls: "implicit",
    authNoteZh: "163 邮箱需开启 IMAP 并使用客户端授权码登录。",
    authNoteEn: "Enable IMAP for 163 Mail and log in with a client authorisation code.",
    authHelpUrl: "https://mail.163.com/",
  },
  {
    id: "net126",
    labelZh: "网易 126 邮箱",
    labelEn: "NetEase 126",
    imapHost: "imap.126.com",
    imapPort: 993,
    imapTls: "implicit",
    smtpHost: "smtp.126.com",
    smtpPort: 465,
    smtpTls: "implicit",
    authNoteZh: "126 邮箱需开启 IMAP 并使用客户端授权码登录。",
    authNoteEn: "Enable IMAP for 126 Mail and log in with a client authorisation code.",
    authHelpUrl: "https://mail.126.com/",
  },
  {
    id: "gmail",
    labelZh: "Gmail（应用专用密码）",
    labelEn: "Gmail (app password)",
    imapHost: "imap.gmail.com",
    imapPort: 993,
    imapTls: "implicit",
    smtpHost: "smtp.gmail.com",
    smtpPort: 465,
    smtpTls: "implicit",
    authNoteZh: "密码栏请填 16 位应用专用密码：先在 Google 账号「安全性」开启两步验证，再进入「应用专用密码」生成；不要填写 Google 登录密码。",
    authNoteEn: "Use a 16-character app password, not your Google password: enable 2-Step Verification in your Google Account, then create one under App passwords.",
    authHelpUrl: "https://myaccount.google.com/apppasswords",
  },
  {
    id: "icloud",
    labelZh: "iCloud 邮箱（应用专用密码）",
    labelEn: "iCloud Mail (app password)",
    imapHost: "imap.mail.me.com",
    imapPort: 993,
    imapTls: "implicit",
    smtpHost: "smtp.mail.me.com",
    smtpPort: 587,
    smtpTls: "starttls",
    authNoteZh: "密码栏请填 App 专用密码：在 Apple 账户「登录与安全 → App 专用密码」生成；需先开启双重认证。",
    authNoteEn: "Use an app-specific password from your Apple Account (Sign-In and Security → App-Specific Passwords); two-factor authentication is required.",
    authHelpUrl: "https://account.apple.com/account/manage",
  },
  {
    id: "generic",
    labelZh: "自定义 IMAP",
    labelEn: "Custom IMAP",
    imapHost: "",
    imapPort: 993,
    imapTls: "implicit",
    smtpHost: "",
    smtpPort: 465,
    smtpTls: "implicit",
    authNoteZh: "自定义 IMAP：请在高级设置里填写服务器地址与端口。",
    authNoteEn: "Custom IMAP: fill in the servers and ports under Advanced.",
    authHelpUrl: "",
  },
];

const INLINE_PNG_BASE64 =
  "iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAYAAADED76LAAAAFElEQVR4nGP8z8Dwn4EIwESMolGFVFEIAJsuAwVkBpBEAAAAAElFTkSuQmCC";

interface MockDb {
  accounts: Account[];
  folders: Folder[];
  messages: Message[];
  bodies: Map<number, MessageBody>;
  attachments: Attachment[];
  nextAccountId: number;
  nextFolderId: number;
  nextMessageId: number;
  features: Record<string, boolean>;
  rules: Rule[];
  nextRuleId: number;
  blocklist: string[];
  allowlist: string[];
  composeSettings: ComposeSettings;
  pendingSends: Map<number, { timer: ReturnType<typeof setTimeout>; input: OutgoingInput }>;
  nextPendingId: number;
  savedSearches: SavedSearch[];
  nextSavedSearchId: number;
  shortcuts: Partial<ShortcutMap>;
  oauthConfig: OAuthConfigInput;
}

const BASE_TS = 1798070400; // 2026-12-24 00:00 UTC

const TEMPLATES: Array<{
  subject: string;
  fromName: string;
  fromAddr: string;
  lines: string[];
}> = [
  {
    subject: "Q4 季度经营分析会 · 材料与议程",
    fromName: "陈启明",
    fromAddr: "qiming.chen@senara.example",
    lines: [
      "各位同事：",
      "附件是 Q4 季度经营分析会的材料初稿，请重点看第二部分「收入结构与续费率」的拆分方式。",
      "会议时间：本周五 14:00，会议室 A。请提前准备各自条线的 3 条关键结论。",
    ],
  },
  {
    subject: "合同修订稿 v3 请确认",
    fromName: "林知夏",
    fromAddr: "zhixia.lin@partner.example",
    lines: [
      "您好：",
      "根据上周电话会议的意见，我们更新了第 7 条（交付验收）与第 12 条（数据保密）的表述，修订稿 v3 见附件。",
      "如无异议，烦请本周四前回复确认，我们随即安排签署。",
    ],
  },
  {
    subject: "Quarterly revenue review — draft deck",
    fromName: "Maya Patel",
    fromAddr: "maya.patel@northwind.example",
    lines: [
      "Hi team,",
      "Sharing the first draft of the quarterly revenue review deck ahead of Thursday's sync. Numbers are preliminary and exclude the two pending renewals.",
      "Please leave comments directly in the deck by Wednesday noon.",
    ],
  },
  {
    subject: "发票已开具：12 月服务费",
    fromName: "财务共享中心",
    fromAddr: "billing@vendor.example",
    lines: [
      "您好：",
      "您 12 月的服务费发票已开具，价税合计 ¥18,600.00，发票号 0441-20261224，电子发票见附件。",
      "如需纸质版请回复本邮件。",
    ],
  },
  {
    subject: "邀请：年度客户答谢晚宴",
    fromName: "苏晚晴",
    fromAddr: "wanqing.su@senara.example",
    lines: [
      "诚邀您参加年度客户答谢晚宴。",
      "时间：12 月 30 日 18:30；地点：江畔宴会厅。请于 12 月 26 日前回复是否出席及随行人数。",
    ],
  },
  {
    subject: "Server maintenance window (Dec 27)",
    fromName: "Cloud Ops",
    fromAddr: "ops@cloud.example",
    lines: [
      "Heads-up: a routine maintenance window is scheduled for Dec 27, 02:00–04:00 UTC.",
      "IMAP connections will be briefly interrupted. Messages will resync automatically once the service is back.",
    ],
  },
  {
    subject: "关于周报模板调整的说明",
    fromName: "周予安",
    fromAddr: "yuan.zhou@senara.example",
    lines: [
      "从下周起，周报模板将调整为「进展 / 风险 / 下周计划」三栏，原「其他事项」并入「风险」。",
      "模板已同步到共享盘，本周仍可按旧模板提交。",
    ],
  },
  {
    subject: "Renewal proposal for 2027",
    fromName: "Daniel Kim",
    fromAddr: "daniel.kim@partner.example",
    lines: [
      "Hello,",
      "Attached is our renewal proposal for 2027, including the revised seat tiers and the multi-year discount options.",
      "Happy to walk through it on a call this week.",
    ],
  },
];

function createDb(): MockDb {
  const account: Account = {
    id: 1,
    email: "lin.chen@senara.example",
    displayName: "陈琳",
    provider: "generic",
    imapHost: "imap.senara.example",
    imapPort: 993,
    imapTls: "implicit",
    smtpHost: "smtp.senara.example",
    smtpPort: 465,
    smtpTls: "implicit",
    username: "lin.chen@senara.example",
    authKind: "password",
    oauthProvider: null,
    createdAt: BASE_TS - 86400 * 30,
    updatedAt: BASE_TS - 86400 * 30,
  };

  const folders: Folder[] = [
    { id: 1, accountId: 1, name: "INBOX", rawName: "INBOX", delimiter: "/", role: "inbox", selectable: true, uidValidity: 1, lastSyncedUid: 40 },
    { id: 2, accountId: 1, name: "已发送", rawName: "&XfJT0ZAB-", delimiter: "/", role: "sent", selectable: true, uidValidity: 1, lastSyncedUid: 3 },
    { id: 3, accountId: 1, name: "草稿箱", rawName: "&V4NXPpCuTvY-", delimiter: "/", role: "drafts", selectable: true, uidValidity: 1, lastSyncedUid: 2 },
    { id: 4, accountId: 1, name: "归档", rawName: "&XfJSIJZk-", delimiter: "/", role: "archive", selectable: true, uidValidity: 1, lastSyncedUid: 6 },
  ];

  const db: MockDb = {
    accounts: [account],
    folders,
    messages: [],
    bodies: new Map(),
    attachments: [],
    nextAccountId: 2,
    nextFolderId: 5,
    nextMessageId: 1,
    features: {},
    rules: [],
    nextRuleId: 1,
    blocklist: [],
    allowlist: [],
    composeSettings: {
      signatures: [],
      templates: [],
      defaultSignatureId: null,
      undoSeconds: 5,
    },
    pendingSends: new Map(),
    nextPendingId: 1,
    savedSearches: [],
    nextSavedSearchId: 1,
    shortcuts: {},
    oauthConfig: { googleClientId: "", googleClientSecret: "", microsoftClientId: "" },
  };

  const inboxTotal = 40;
  for (let i = 0; i < inboxTotal; i += 1) {
    const template = TEMPLATES[i % TEMPLATES.length];
    const round = Math.floor(i / TEMPLATES.length);
    const subject = round === 0 ? template.subject : `${template.subject}（${round + 1}）`;
    const id = db.nextMessageId++;
    const dateTs = BASE_TS - i * 3600 - 600;
    const hasAttachment = [1, 3, 7].includes(i % TEMPLATES.length);
    const message: Message = {
      id,
      accountId: 1,
      folderId: 1,
      uid: i + 1,
      messageId: `<mock-${id}@senara.example>`,
      inReplyTo: null,
      references: null,
      threadId: null,
      subject,
      fromName: template.fromName,
      fromAddr: template.fromAddr,
      toAddrs: ["lin.chen@senara.example"],
      ccAddrs: [],
      dateTs,
      internalDate: dateTs,
      size: 2048 + i * 37,
      snippet: template.lines[1]?.slice(0, 80) ?? "",
      hasAttachments: hasAttachment,
      isRead: i > 4,
      isStarred: i === 1 || i === 4,
      isAnswered: false,
      isDraft: false,
      isDeleted: false,
      flags: i > 4 ? ["\\Seen"] : [],
      bodyFetched: false,
    };
    db.messages.push(message);

    const paragraphs = template.lines
      .map((line) => `<p>${line}</p>`)
      .join("");
    const tracker =
      i % 6 === 0
        ? '<img src="https://tracker.example/open.gif" width="1" height="1" alt="">'
        : "";
    const cidImage =
      i === 0 ? '<p><img src="cid:logo@senara" alt="Senara logo"></p>' : "";
    const html = `<div>${paragraphs}${cidImage}${tracker}<p>—<br>${template.fromName}</p></div>`;
    db.bodies.set(id, {
      messageId: id,
      textPlain: `${template.lines.join("\n\n")}\n\n—\n${template.fromName}`,
      htmlRaw: html,
      htmlClean: html,
      fetchedAt: BASE_TS,
    });

    if (i === 0) {
      db.attachments.push({
        id: db.attachments.length + 1,
        messageId: id,
        filename: "logo.png",
        contentType: "image/png",
        size: 8,
        sha256: "mock-inline-logo",
        contentId: "logo@senara",
        isInline: true,
      });
    }
    if (hasAttachment) {
      db.attachments.push({
        id: db.attachments.length + 1,
        messageId: id,
        filename: i % 2 === 0 ? "季度经营分析会材料.pdf" : "contract-v3.pdf",
        contentType: "application/pdf",
        size: 184_320 + i * 1024,
        sha256: `mock-pdf-${id}`,
        contentId: null,
        isInline: false,
      });
    }
  }

  // A three-message conversation on the first inbox message so conversation
  // grouping and the reading-pane thread strip are visible in the preview.
  const root = db.messages[0];
  const replies = [
    {
      fromName: "陈琳",
      fromAddr: "lin.chen@senara.example",
      lines: ["收到，材料已看。第二部分「收入结构与续费率」我再补一版口径说明。"],
      offset: 200,
    },
    {
      fromName: "周予安",
      fromAddr: "yuan.zhou@senara.example",
      lines: ["周报模板调整后，数据口径需要对齐，我已整理三处差异。"],
      offset: 450,
    },
  ];
  replies.forEach((reply, index) => {
    const id = db.nextMessageId++;
    const dateTs = root.dateTs + reply.offset;
    const subject = `Re: ${root.subject}`;
    db.messages.push({
      id,
      accountId: 1,
      folderId: 1,
      uid: 41 + index,
      messageId: `<mock-reply-${id}@senara.example>`,
      inReplyTo: root.messageId,
      references: root.messageId,
      threadId: null,
      subject,
      fromName: reply.fromName,
      fromAddr: reply.fromAddr,
      toAddrs: [root.fromAddr],
      ccAddrs: [],
      dateTs,
      internalDate: dateTs,
      size: 1400,
      snippet: reply.lines[0],
      hasAttachments: false,
      isRead: true,
      isStarred: false,
      isAnswered: false,
      isDraft: false,
      isDeleted: false,
      flags: ["\\Seen"],
      bodyFetched: true,
    });
    const html = reply.lines.map((line) => `<p>${line}</p>`).join("");
    db.bodies.set(id, {
      messageId: id,
      textPlain: reply.lines.join("\n\n"),
      htmlRaw: html,
      htmlClean: html,
      fetchedAt: BASE_TS,
    });
  });

  // Sent and draft folders with a few messages each.
  const extra: Array<{ folderId: number; subject: string; to: string; lines: string[] }> = [
    { folderId: 2, subject: "Re: 合同修订稿 v3 请确认", to: "zhixia.lin@partner.example", lines: ["知夏你好：", "修订稿已确认，本周四前可以签署。"] },
    { folderId: 2, subject: "Q4 会议材料反馈", to: "qiming.chen@senara.example", lines: ["陈总：", "第二部分拆分方式已按周会意见调整，请查收。"] },
    { folderId: 3, subject: "（草稿）2027 年预算框架", to: "finance@senara.example", lines: ["各位：", "以下是 2027 年预算框架的初步想法……"] },
    { folderId: 4, subject: "2026 年项目归档清单", to: "pm@senara.example", lines: ["附件为 2026 年项目归档清单，请核对。"] },
  ];
  extra.forEach((item, index) => {
    const id = db.nextMessageId++;
    const dateTs = BASE_TS - (index + 2) * 86400;
    db.messages.push({
      id,
      accountId: 1,
      folderId: item.folderId,
      uid: index + 1,
      messageId: `<mock-sent-${id}@senara.example>`,
      inReplyTo: null,
      references: null,
      threadId: null,
      subject: item.subject,
      fromName: "陈琳",
      fromAddr: "lin.chen@senara.example",
      toAddrs: [item.to],
      ccAddrs: [],
      dateTs,
      internalDate: dateTs,
      size: 1024,
      snippet: item.lines[1] ?? "",
      hasAttachments: false,
      isRead: true,
      isStarred: false,
      isAnswered: false,
      isDraft: item.folderId === 3,
      isDeleted: false,
      flags: ["\\Seen"],
      bodyFetched: false,
    });
    db.bodies.set(id, {
      messageId: id,
      textPlain: item.lines.join("\n\n"),
      htmlRaw: item.lines.map((line) => `<p>${line}</p>`).join(""),
      htmlClean: item.lines.map((line) => `<p>${line}</p>`).join(""),
      fetchedAt: BASE_TS,
    });
  });

  // Assign persistent thread ids (mirroring the Rust store) so conversations
  // can be followed across folders, e.g. INBOX original + Sent reply.
  const threadBySubject = new Map<string, number>();
  let nextThreadId = 1;
  for (const message of db.messages) {
    let subject = message.subject.trim();
    for (let i = 0; i < 32; i += 1) {
      const next = subject.replace(/^\s*(re|fwd?|fw|回复|答复|转发)\s*[:：]\s*/i, "");
      if (next === subject) break;
      subject = next;
    }
    const key = subject.replace(/\s+/g, " ").toLowerCase();
    let threadId = threadBySubject.get(key);
    if (threadId == null) {
      threadId = nextThreadId++;
      threadBySubject.set(key, threadId);
    }
    message.threadId = threadId;
  }

  return db;
}

let db = createDb();

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function sortNewest(messages: Message[]): Message[] {
  return [...messages].sort((a, b) => b.dateTs - a.dateTs || b.id - a.id);
}

export async function listAccounts(): Promise<Account[]> {
  return clone(db.accounts);
}

export async function providerPresets(): Promise<ProviderPreset[]> {
  return clone(PRESETS);
}

export async function guessProvider(email: string): Promise<ProviderPreset> {
  const domain = email.split("@")[1]?.toLowerCase() ?? "";
  const id = domain.includes("qq.com")
    ? "qq"
    : domain === "163.com"
      ? "net163"
      : domain === "126.com"
        ? "net126"
        : domain === "gmail.com" || domain === "googlemail.com"
          ? "gmail"
          : domain === "icloud.com" || domain === "me.com" || domain === "mac.com"
            ? "icloud"
            : "generic";
  return clone(PRESETS.find((preset) => preset.id === id) ?? PRESETS[5]);
}

export async function addAccount(input: AccountInput): Promise<Account> {
  const now = Math.floor(Date.now() / 1000);
  const existing = db.accounts.find((account) => account.email === input.email);
  const id = existing?.id ?? db.nextAccountId++;
  const account: Account = {
    id,
    email: input.email,
    displayName: input.displayName,
    provider: input.provider,
    imapHost: input.imapHost,
    imapPort: input.imapPort,
    imapTls: input.imapTls,
    smtpHost: input.smtpHost,
    smtpPort: input.smtpPort,
    smtpTls: input.smtpTls,
    username: input.username || input.email,
    authKind: "password",
    oauthProvider: null,
    createdAt: existing?.createdAt ?? now,
    updatedAt: now,
  };
  if (existing) {
    db.accounts = db.accounts.map((item) => (item.id === id ? account : item));
  } else {
    db.accounts.push(account);
    db.folders.push({
      id: db.nextFolderId++,
      accountId: id,
      name: "INBOX",
      rawName: "INBOX",
      delimiter: "/",
      role: "inbox",
      selectable: true,
      uidValidity: null,
      lastSyncedUid: 0,
    });
  }
  return clone(account);
}

export async function removeAccount(accountId: number): Promise<void> {
  db.accounts = db.accounts.filter((account) => account.id !== accountId);
  db.folders = db.folders.filter((folder) => folder.accountId !== accountId);
  db.messages = db.messages.filter((message) => message.accountId !== accountId);
}

export async function listFolders(accountId: number): Promise<Folder[]> {
  return clone(db.folders.filter((folder) => folder.accountId === accountId));
}

export async function listMessages(
  folderId: number,
  limit = 100,
  offset = 0,
): Promise<Message[]> {
  return clone(sortNewest(db.messages.filter((message) => message.folderId === folderId)).slice(offset, offset + limit));
}

export async function listThreadMessages(threadId: number): Promise<Message[]> {
  return clone(sortNewest(db.messages.filter((message) => message.threadId === threadId)));
}

export async function getMessage(messageId: number): Promise<Message | null> {
  return clone(db.messages.find((message) => message.id === messageId) ?? null);
}

export async function getMessageBody(messageId: number): Promise<MessageBody | null> {
  const body = db.bodies.get(messageId);
  return body ? clone(body) : null;
}

export async function listAttachments(messageId: number): Promise<Attachment[]> {
  return clone(db.attachments.filter((attachment) => attachment.messageId === messageId));
}

export async function getAttachmentData(
  _messageId: number,
  attachmentId: number,
): Promise<AttachmentData | null> {
  const attachment = db.attachments.find((item) => item.id === attachmentId);
  if (!attachment) return null;
  if (attachment.sha256 === "mock-inline-logo") {
    return { contentType: "image/png", dataBase64: INLINE_PNG_BASE64 };
  }
  // Other mock attachments are placeholders; return an empty payload.
  return { contentType: attachment.contentType, dataBase64: "" };
}

export async function searchMessages(
  query: string,
  accountId?: number | null,
  folderId?: number | null,
  limit = 200,
): Promise<Message[]> {
  const parsed = parseSearchQuery(query);
  const terms = parsed.terms.map((term) => term.toLowerCase());
  const matches = db.messages.filter((message) => {
    if (message.isDeleted) return false;
    if (accountId != null && message.accountId !== accountId) return false;
    if (folderId != null && message.folderId !== folderId) return false;
    const body = db.bodies.get(message.id);
    const haystack = [
      message.subject,
      message.fromName,
      message.fromAddr,
      message.toAddrs.join(" "),
      body?.textPlain ?? "",
    ]
      .join("\n")
      .toLowerCase();
    if (!terms.every((term) => haystack.includes(term))) return false;
    const fromText = `${message.fromName} ${message.fromAddr}`.toLowerCase();
    if (parsed.from.some((value) => !fromText.includes(value))) return false;
    const toText = [...message.toAddrs, ...message.ccAddrs].join(" ").toLowerCase();
    if (parsed.to.some((value) => !toText.includes(value))) return false;
    if (parsed.subject.some((value) => !message.subject.toLowerCase().includes(value))) {
      return false;
    }
    if (parsed.hasAttachments && !message.hasAttachments) return false;
    if (parsed.isRead !== undefined && message.isRead !== parsed.isRead) return false;
    if (parsed.isStarred !== undefined && message.isStarred !== parsed.isStarred) {
      return false;
    }
    if (parsed.isAnswered !== undefined && message.isAnswered !== parsed.isAnswered) {
      return false;
    }
    const date = message.dateTs || message.internalDate;
    if (parsed.since !== undefined && date < parsed.since) return false;
    if (parsed.before !== undefined && date >= parsed.before) return false;
    return true;
  });
  return clone(sortNewest(matches).slice(0, limit));
}

export async function unreadCounts(): Promise<FolderUnread[]> {
  const excluded = new Set(
    db.folders
      .filter((folder) => ["spam", "trash", "drafts"].includes(folder.role ?? ""))
      .map((folder) => folder.id),
  );
  const counts = new Map<number, FolderUnread>();
  for (const message of db.messages) {
    if (message.isRead || message.isDeleted || excluded.has(message.folderId)) continue;
    const entry = counts.get(message.folderId);
    if (entry) entry.unread += 1;
    else {
      counts.set(message.folderId, {
        folderId: message.folderId,
        accountId: message.accountId,
        unread: 1,
      });
    }
  }
  return clone([...counts.values()]);
}

export async function setUiLanguage(_locale: string): Promise<void> {
  // The mock backend has no desktop notifications; nothing to persist.
}

export async function setMessageFlags(messageId: number, patch: FlagPatch): Promise<boolean> {
  const message = db.messages.find((item) => item.id === messageId);
  if (!message) return false;
  if (patch.isRead !== undefined) message.isRead = patch.isRead;
  if (patch.isStarred !== undefined) message.isStarred = patch.isStarred;
  if (patch.isAnswered !== undefined) message.isAnswered = patch.isAnswered;
  if (patch.isDeleted !== undefined) message.isDeleted = patch.isDeleted;
  return true;
}

/** Test helper: reset the in-memory database. */
export function resetMockDb(): void {
  db = createDb();
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
}

function appendOutgoing(input: OutgoingInput, role: "sent" | "drafts"): void {
  const account =
    db.accounts.find((item) => item.id === input.accountId) ?? db.accounts[0];
  if (!account) return;
  const folder = db.folders.find(
    (item) => item.accountId === account.id && item.role === role,
  );
  if (!folder) return;
  const now = Math.floor(Date.now() / 1000);
  const id = db.nextMessageId++;
  const uid =
    db.messages
      .filter((message) => message.folderId === folder.id)
      .reduce((max, message) => Math.max(max, message.uid), 0) + 1;
  const isDraft = role === "drafts";
  const text = input.textBody ?? "";
  const html =
    input.htmlBody ??
    (text ? `<p>${escapeHtml(text).replace(/\n/g, "<br>")}</p>` : "");
  db.messages.push({
    id,
    accountId: account.id,
    folderId: folder.id,
    uid,
    messageId: `<mock-${id}@senara.example>`,
    inReplyTo: input.inReplyTo ?? null,
    references: input.references ?? null,
    threadId: null,
    subject: input.subject,
    fromName: input.fromName || account.displayName || account.email,
    fromAddr: account.email,
    toAddrs: input.to,
    ccAddrs: input.cc,
    dateTs: now,
    internalDate: now,
    size: 1200 + text.length,
    snippet: text.replace(/\s+/g, " ").trim().slice(0, 90),
    hasAttachments: input.attachments.length > 0,
    isRead: true,
    isStarred: false,
    isAnswered: false,
    isDraft,
    isDeleted: false,
    flags: isDraft ? ["\\Draft", "\\Seen"] : ["\\Seen"],
    bodyFetched: true,
  });
  db.bodies.set(id, {
    messageId: id,
    textPlain: text,
    htmlRaw: html,
    htmlClean: html,
    fetchedAt: now,
  });
}

export async function sendMessage(
  input: OutgoingInput,
  undoSeconds = 0,
): Promise<SendResult> {
  const now = Math.floor(Date.now() / 1000);
  const delay =
    input.scheduleAt != null && input.scheduleAt > now
      ? input.scheduleAt - now
      : undoSeconds > 0
        ? undoSeconds
        : 0;
  if (delay > 0) {
    const id = db.nextPendingId++;
    const timer = setTimeout(() => {
      db.pendingSends.delete(id);
      appendOutgoing(input, "sent");
    }, delay * 1000);
    db.pendingSends.set(id, { timer, input });
    return { queuedId: id, undoSeconds };
  }
  appendOutgoing(input, "sent");
  return { queuedId: null, undoSeconds: 0 };
}

export async function cancelPendingSend(id: number): Promise<boolean> {
  const pending = db.pendingSends.get(id);
  if (!pending) return false;
  clearTimeout(pending.timer);
  db.pendingSends.delete(id);
  return true;
}

export async function getComposeSettings(): Promise<ComposeSettings> {
  return clone(db.composeSettings);
}

export async function setComposeSettings(settings: ComposeSettings): Promise<void> {
  db.composeSettings = clone(settings);
}

export async function listContacts(limit = 100): Promise<Array<[string, string]>> {
  const counts = new Map<string, { name: string; count: number }>();
  const add = (name: string, addr: string) => {
    const key = addr.trim().toLowerCase();
    if (!key || !key.includes("@")) return;
    const entry = counts.get(key) ?? { name: "", count: 0 };
    if (!entry.name && name.trim()) entry.name = name.trim();
    entry.count += 1;
    counts.set(key, entry);
  };
  for (const message of db.messages) {
    add(message.fromName, message.fromAddr);
    for (const addr of message.toAddrs) add("", addr);
    for (const addr of message.ccAddrs) add("", addr);
  }
  return [...counts.entries()]
    .sort((a, b) => b[1].count - a[1].count || a[0].localeCompare(b[0]))
    .slice(0, limit)
    .map(([addr, entry]) => [entry.name, addr]);
}

export async function saveDraft(input: OutgoingInput): Promise<void> {
  appendOutgoing(input, "drafts");
}

const ALL_FEATURES = [
  "threading",
  "rules",
  "signatures",
  "templates",
  "scheduled_send",
  "undo_send",
  "contact_autocomplete",
  "saved_searches",
  "command_palette",
  "custom_shortcuts",
  "exports",
];

export async function getFeatures(): Promise<Record<string, boolean>> {
  const result: Record<string, boolean> = {};
  for (const key of ALL_FEATURES) result[key] = db.features[key] ?? true;
  return result;
}

export async function setFeature(key: string, enabled: boolean): Promise<Record<string, boolean>> {
  db.features[key] = enabled;
  return clone(db.features);
}

export async function listRules(): Promise<Rule[]> {
  return clone(db.rules);
}

export async function addRule(input: NewRule): Promise<Rule> {
  const rule: Rule = {
    id: db.nextRuleId++,
    accountId: input.accountId,
    name: input.name.trim(),
    enabled: input.enabled,
    condition: clone(input.condition),
    action: clone(input.action),
    createdAt: Math.floor(Date.now() / 1000),
  };
  db.rules.push(rule);
  return clone(rule);
}

export async function setRuleEnabled(ruleId: number, enabled: boolean): Promise<boolean> {
  const rule = db.rules.find((item) => item.id === ruleId);
  if (!rule) return false;
  rule.enabled = enabled;
  return true;
}

export async function deleteRule(ruleId: number): Promise<boolean> {
  const before = db.rules.length;
  db.rules = db.rules.filter((item) => item.id !== ruleId);
  return db.rules.length < before;
}

export async function getPatternList(key: "blocklist" | "allowlist"): Promise<string[]> {
  return clone(key === "blocklist" ? db.blocklist : db.allowlist);
}

export async function setPatternList(key: "blocklist" | "allowlist", patterns: string[]): Promise<void> {
  const target = key === "blocklist" ? db.blocklist : db.allowlist;
  target.splice(0, target.length, ...patterns.map((item) => item.trim()).filter(Boolean));
}

export async function listSavedSearches(): Promise<SavedSearch[]> {
  return clone(db.savedSearches);
}

export async function addSavedSearch(name: string, query: string): Promise<SavedSearch> {
  const item: SavedSearch = {
    id: db.nextSavedSearchId++,
    name: name.trim(),
    query: query.trim(),
    createdAt: Math.floor(Date.now() / 1000),
  };
  db.savedSearches.push(item);
  return clone(item);
}

export async function deleteSavedSearch(id: number): Promise<boolean> {
  const before = db.savedSearches.length;
  db.savedSearches = db.savedSearches.filter((item) => item.id !== id);
  return db.savedSearches.length < before;
}

export async function getShortcuts(): Promise<Partial<ShortcutMap>> {
  return clone(db.shortcuts);
}

export async function setShortcuts(shortcuts: Partial<ShortcutMap>): Promise<void> {
  db.shortcuts = clone(shortcuts);
}

export async function exportMessage(
  messageId: number,
  format: "eml" | "html" | "md",
): Promise<ExportResult> {
  const message = db.messages.find((item) => item.id === messageId);
  const body = db.bodies.get(messageId);
  if (!message) throw new Error("邮件不存在");
  const stem = (message.subject || `message-${messageId}`)
    .replace(/[^\w\u4e00-\u9fff-]+/g, "-")
    .slice(0, 48);
  const plain = body?.textPlain ?? "";
  let content = "";
  let mime = "text/plain; charset=utf-8";
  let ext = format;
  if (format === "eml") {
    content = `From: ${message.fromName} <${message.fromAddr}>\r\nTo: ${message.toAddrs.join(", ")}\r\nSubject: ${message.subject}\r\nDate: ${message.dateTs}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n${plain}`;
    mime = "message/rfc822";
  } else if (format === "html") {
    content = `<!doctype html><html><head><meta charset="utf-8"><title>${message.subject}</title></head><body><h1>${message.subject}</h1><pre>${plain}</pre></body></html>`;
    mime = "text/html; charset=utf-8";
  } else {
    content = `# ${message.subject}\n\n- From: ${message.fromName} <${message.fromAddr}>\n- To: ${message.toAddrs.join(", ")}\n\n${plain}\n`;
    mime = "text/markdown; charset=utf-8";
  }
  const bytes = new TextEncoder().encode(content);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return { filename: `${stem}.${ext}`, mime, dataBase64: btoa(binary) };
}

// ---------------------------------------------------------------------------
// OAuth sign-in (demo backend: browser preview cannot open the system browser,
// so a demo Gmail / Outlook account is created immediately)
// ---------------------------------------------------------------------------

export async function oauthProviders(): Promise<OAuthProviderInfo[]> {
  return [
    {
      id: "google",
      label: "Google · Gmail",
      descriptionZh: "使用系统浏览器登录 Google 账号并授权 Gmail 收发信，无需应用专用密码。",
      descriptionEn: "Sign in with Google in your system browser — no app password needed.",
      configured: true,
    },
    {
      id: "microsoft",
      label: "Microsoft · Outlook / 365",
      descriptionZh: "使用系统浏览器登录 Microsoft 账号（Outlook.com / Microsoft 365），无需密码。",
      descriptionEn: "Sign in with Microsoft in your system browser (Outlook.com / Microsoft 365) — no password needed.",
      configured: true,
    },
  ];
}

const OAUTH_DEMO: Record<
  string,
  {
    email: string;
    displayName: string;
    provider: string;
    imapHost: string;
    imapPort: number;
    imapTls: "implicit" | "starttls";
    smtpHost: string;
    smtpPort: number;
    smtpTls: "implicit" | "starttls";
  }
> = {
  google: {
    email: "lin.chen@gmail.com",
    displayName: "陈琳（Gmail）",
    provider: "gmail",
    imapHost: "imap.gmail.com",
    imapPort: 993,
    imapTls: "implicit",
    smtpHost: "smtp.gmail.com",
    smtpPort: 465,
    smtpTls: "implicit",
  },
  microsoft: {
    email: "lin.chen@outlook.com",
    displayName: "陈琳（Outlook）",
    provider: "outlook",
    imapHost: "outlook.office365.com",
    imapPort: 993,
    imapTls: "implicit",
    smtpHost: "smtp.office365.com",
    smtpPort: 587,
    smtpTls: "starttls",
  },
};

export async function startOAuthLogin(provider: string): Promise<Account> {
  const demo = OAUTH_DEMO[provider];
  if (!demo) throw new Error("不支持的登录服务商");
  const account = await addAccount({
    email: demo.email,
    displayName: demo.displayName,
    provider: demo.provider,
    imapHost: demo.imapHost,
    imapPort: demo.imapPort,
    imapTls: demo.imapTls,
    smtpHost: demo.smtpHost,
    smtpPort: demo.smtpPort,
    smtpTls: demo.smtpTls,
    username: demo.email,
    password: "oauth",
  });
  const updated: Account = {
    ...account,
    authKind: "oauth2",
    oauthProvider: provider,
    updatedAt: Math.floor(Date.now() / 1000),
  };
  db.accounts = db.accounts.map((item) => (item.id === account.id ? updated : item));
  return clone(updated);
}

export async function reauthOAuth(accountId: number): Promise<Account> {
  const account = db.accounts.find((item) => item.id === accountId);
  if (!account) throw new Error("账号不存在");
  if (account.authKind !== "oauth2") {
    throw new Error("该账号使用密码 / 授权码登录，无需 OAuth 重新授权");
  }
  const updated: Account = { ...account, updatedAt: Math.floor(Date.now() / 1000) };
  db.accounts = db.accounts.map((item) => (item.id === accountId ? updated : item));
  return clone(updated);
}

function oauthConfigView(): OAuthConfig {
  const config = db.oauthConfig;
  return {
    googleClientId: config.googleClientId,
    googleClientSecret: config.googleClientSecret,
    microsoftClientId: config.microsoftClientId,
    builtinGoogle: false,
    builtinMicrosoft: false,
    googleReady: config.googleClientId.trim().length > 0,
    microsoftReady: config.microsoftClientId.trim().length > 0,
  };
}

export async function getOAuthConfig(): Promise<OAuthConfig> {
  return oauthConfigView();
}

export async function setOAuthConfig(input: OAuthConfigInput): Promise<OAuthConfig> {
  db.oauthConfig = {
    googleClientId: input.googleClientId.trim(),
    googleClientSecret: input.googleClientSecret.trim(),
    microsoftClientId: input.microsoftClientId.trim(),
  };
  return oauthConfigView();
}
