import { beforeEach, describe, expect, it } from "vitest";
import {
  buildOutgoingInput,
  createNewDraft,
  createReplyDraft,
  htmlToText,
  inspectDraft,
  invalidAddresses,
  isEmptyHtml,
  isValidAddress,
  parseAddresses,
  replyReferences,
  withSubjectPrefix,
  type ComposeAttachmentDraft,
} from "./compose";
import * as mock from "./mock";
import type { Account, Message, MessageBody } from "./types";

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
  createdAt: 1,
  updatedAt: 1,
};

const message: Message = {
  id: 7,
  accountId: 1,
  folderId: 1,
  uid: 7,
  messageId: "<m7@partner.example>",
  inReplyTo: "<root@partner.example>",
  references: "<root@partner.example>",
  threadId: null,
  subject: "合同修订稿 v3 请确认",
  fromName: "林知夏",
  fromAddr: "zhixia.lin@partner.example",
  toAddrs: ["lin.chen@senara.example", "bob@partner.example"],
  ccAddrs: ["carol@partner.example"],
  dateTs: 1798070400,
  internalDate: 1798070400,
  size: 2048,
  snippet: "请确认第 7 条",
  hasAttachments: true,
  isRead: true,
  isStarred: false,
  isAnswered: false,
  isDraft: false,
  isDeleted: false,
  flags: [],
  bodyFetched: true,
};

const body: MessageBody = {
  messageId: 7,
  textPlain: "您好：\n请确认 <b>第 7 条</b> 与第 12 条。",
  htmlRaw: null,
  htmlClean: null,
  fetchedAt: 1,
};

const carried: ComposeAttachmentDraft = {
  id: "orig-1",
  filename: "contract-v3.pdf",
  contentType: "application/pdf",
  size: 1024,
  dataBase64: "JVBERi0=",
};

describe("address helpers", () => {
  it("splits, trims and deduplicates recipient fields", () => {
    expect(
      parseAddresses("a@x.com, b@y.com; A@X.com\n c@z.com；"),
    ).toEqual(["a@x.com", "b@y.com", "c@z.com"]);
    expect(parseAddresses("  , ; ")).toEqual([]);
  });

  it("validates addresses", () => {
    expect(isValidAddress("lin.chen@senara.example")).toBe(true);
    expect(isValidAddress("not-an-address")).toBe(false);
    expect(isValidAddress("a@b")).toBe(false);
    expect(isValidAddress("a b@c.com")).toBe(false);
    expect(invalidAddresses(["ok@x.com", "bad", "b@y.org"])).toEqual(["bad"]);
  });
});

describe("subject prefixes", () => {
  it("adds Re: / Fwd: once and keeps existing prefixes", () => {
    expect(withSubjectPrefix("Re", "合同修订稿")).toBe("Re: 合同修订稿");
    expect(withSubjectPrefix("Re", "Re: 合同修订稿")).toBe("Re: 合同修订稿");
    expect(withSubjectPrefix("Re", "回复：合同修订稿")).toBe("回复：合同修订稿");
    expect(withSubjectPrefix("Fwd", "合同修订稿")).toBe("Fwd: 合同修订稿");
    expect(withSubjectPrefix("Fwd", "Fwd: 合同修订稿")).toBe("Fwd: 合同修订稿");
    expect(withSubjectPrefix("Fwd", "转发: 合同修订稿")).toBe("转发: 合同修订稿");
    expect(withSubjectPrefix("Re", "")).toBe("Re:");
  });

  it("builds a references chain that ends with the parent id, capped at 20", () => {
    expect(replyReferences({ references: "<a@x> <b@x>", messageId: "<c@x>" })).toEqual([
      "<a@x>",
      "<b@x>",
      "<c@x>",
    ]);
    expect(replyReferences({ references: "<a@x> <c@x>", messageId: "<c@x>" })).toEqual([
      "<a@x>",
      "<c@x>",
    ]);
    expect(replyReferences({ references: null, messageId: null })).toEqual([]);
    const many = Array.from({ length: 25 }, (_, index) => `<id${index}@x>`).join(" ");
    const chain = replyReferences({ references: many, messageId: "<last@x>" });
    expect(chain).toHaveLength(20);
    expect(chain[19]).toBe("<last@x>");
  });
});

describe("HTML helpers", () => {
  it("converts editor HTML to readable plain text", () => {
    expect(htmlToText("<p>你好</p><p>第二行<br>第三行</p>")).toBe(
      "你好\n第二行\n第三行",
    );
    expect(htmlToText("<ul><li>一</li><li>二</li></ul>")).toBe("- 一\n- 二");
    expect(htmlToText("<p>A &amp; B &lt;tag&gt; &quot;q&quot; &#39;s&#39;</p>")).toBe(
      'A & B <tag> "q" \'s\'',
    );
    expect(htmlToText("")).toBe("");
  });

  it("detects empty editor documents", () => {
    expect(isEmptyHtml("")).toBe(true);
    expect(isEmptyHtml("<p></p>")).toBe(true);
    expect(isEmptyHtml("<p><br></p>")).toBe(true);
    expect(isEmptyHtml("<p>&nbsp;</p>")).toBe(true);
    expect(isEmptyHtml("<p>hi</p>")).toBe(false);
    expect(isEmptyHtml('<p><img src="cid:x"></p>')).toBe(false);
    expect(isEmptyHtml("<hr>")).toBe(false);
  });
});

describe("reply / reply-all / forward drafts", () => {
  it("reply addresses only the sender and quotes the original", () => {
    const draft = createReplyDraft({
      mode: "reply",
      account,
      message,
      body,
      attachments: [carried],
      locale: "zh-CN",
    });
    expect(draft.kind).toBe("reply");
    expect(draft.to).toBe("zhixia.lin@partner.example");
    expect(draft.cc).toBe("");
    expect(draft.showCc).toBe(false);
    expect(draft.subject).toBe("Re: 合同修订稿 v3 请确认");
    expect(draft.inReplyTo).toBe("<m7@partner.example>");
    expect(draft.references).toBe("<root@partner.example> <m7@partner.example>");
    expect(draft.html).toContain("<blockquote>");
    expect(draft.html).toContain("&lt;b&gt;第 7 条&lt;/b&gt;");
    expect(draft.html).not.toContain("<b>第 7 条</b>");
    expect(draft.attachments).toHaveLength(1);
    expect(draft.sourceMessageId).toBe(7);
  });

  it("reply-all keeps other recipients and excludes the account itself", () => {
    const draft = createReplyDraft({
      mode: "replyAll",
      account,
      message,
      body,
      attachments: [],
      locale: "zh-CN",
    });
    expect(draft.to).toBe("zhixia.lin@partner.example, bob@partner.example");
    expect(draft.cc).toBe("carol@partner.example");
    expect(draft.showCc).toBe(true);
    expect(draft.subject.startsWith("Re: ")).toBe(true);
    expect(draft.to).not.toContain("lin.chen@senara.example");
  });

  it("reply-all on a message sent by the account goes to the original recipients", () => {
    const draft = createReplyDraft({
      mode: "replyAll",
      account,
      message: {
        ...message,
        fromAddr: "lin.chen@senara.example",
        toAddrs: ["bob@partner.example"],
        ccAddrs: ["carol@partner.example"],
      },
      body,
      attachments: [],
      locale: "en-US",
    });
    expect(draft.to).toBe("bob@partner.example");
    expect(draft.cc).toBe("carol@partner.example");
    expect(draft.html).toContain("wrote:");
  });

  it("forward clears recipients, keeps attachments and is not threaded", () => {
    const draft = createReplyDraft({
      mode: "forward",
      account,
      message,
      body,
      attachments: [carried],
      locale: "en-US",
    });
    expect(draft.kind).toBe("forward");
    expect(draft.to).toBe("");
    expect(draft.cc).toBe("");
    expect(draft.subject).toBe("Fwd: 合同修订稿 v3 请确认");
    expect(draft.inReplyTo).toBeNull();
    expect(draft.references).toBeNull();
    expect(draft.html).toContain("Forwarded message");
    expect(draft.html).toContain("From: 林知夏");
    expect(draft.attachments).toEqual([carried]);
  });

  it("falls back to the HTML body or snippet when no plain text exists", () => {
    const draft = createReplyDraft({
      mode: "reply",
      account,
      message,
      body: {
        messageId: 7,
        textPlain: null,
        htmlRaw: "<p>HTML only</p>",
        htmlClean: "<p>HTML only</p>",
        fetchedAt: 1,
      },
      attachments: [],
      locale: "en-US",
    });
    expect(draft.html).toContain("HTML only");
  });
});

describe("draft inspection and outgoing payload", () => {
  it("flags blank drafts and invalid addresses", () => {
    expect(
      inspectDraft({ to: "", cc: "", bcc: "", subject: "", html: "<p></p>" })
        .isBlank,
    ).toBe(true);
    const inspection = inspectDraft({
      to: "good@x.com, bad",
      cc: "",
      bcc: "",
      subject: "Hi",
      html: "<p>Body</p>",
    });
    expect(inspection.recipients).toEqual(["good@x.com", "bad"]);
    expect(inspection.invalid).toEqual(["bad"]);
    expect(inspection.isBlank).toBe(false);
  });

  it("builds the backend payload with parsed recipients and text fallback", () => {
    const input = buildOutgoingInput({
      accountId: 1,
      fromName: "陈琳",
      to: "bob@x.com, carol@y.com",
      cc: "",
      bcc: "dave@z.com",
      subject: "  周报  ",
      html: "<p>第一段</p><p>第二段</p>",
      text: "",
      inReplyTo: "<m7@partner.example>",
      references: "<root@x> <m7@partner.example>",
      attachments: [carried],
    });
    expect(input.to).toEqual(["bob@x.com", "carol@y.com"]);
    expect(input.bcc).toEqual(["dave@z.com"]);
    expect(input.subject).toBe("周报");
    expect(input.htmlBody).toBe("<p>第一段</p><p>第二段</p>");
    expect(input.textBody).toBe("第一段\n第二段");
    expect(input.attachments).toEqual([
      {
        filename: "contract-v3.pdf",
        contentType: "application/pdf",
        dataBase64: "JVBERi0=",
      },
    ]);

    const emptyBody = buildOutgoingInput({
      accountId: 1,
      fromName: "陈琳",
      to: "bob@x.com",
      cc: "",
      bcc: "",
      subject: "Only subject",
      html: "<p></p>",
      text: "",
      inReplyTo: null,
      references: null,
      attachments: [],
    });
    expect(emptyBody.htmlBody).toBeNull();
    expect(emptyBody.textBody).toBe("");
  });

  it("creates unique keys for new drafts", () => {
    const first = createNewDraft(1);
    const second = createNewDraft(1);
    expect(first.kind).toBe("new");
    expect(first.html).toBe("");
    expect(second.key).not.toBe(first.key);
  });
});

describe("mock compose backend", () => {
  beforeEach(() => {
    mock.resetMockDb();
  });

  it("stores sent messages in Sent and drafts in Drafts", async () => {
    await mock.sendMessage({
      accountId: 1,
      fromName: "陈琳",
      to: ["bob@x.com"],
      cc: [],
      bcc: [],
      subject: "Quarterly hello",
      textBody: "Body text",
      htmlBody: "<p>Body text</p>",
      inReplyTo: "<m7@partner.example>",
      references: "<m7@partner.example>",
      attachments: [],
    });
    const sent = await mock.listMessages(2, 100, 0);
    const sentMessage = sent.find((item) => item.subject === "Quarterly hello");
    expect(sentMessage).toBeDefined();
    expect(sentMessage?.toAddrs).toEqual(["bob@x.com"]);
    expect(sentMessage?.fromAddr).toBe("lin.chen@senara.example");
    expect(sentMessage?.inReplyTo).toBe("<m7@partner.example>");
    const sentBody = await mock.getMessageBody(sentMessage!.id);
    expect(sentBody?.htmlClean).toContain("<p>Body text</p>");

    await mock.saveDraft({
      accountId: 1,
      fromName: "陈琳",
      to: [],
      cc: [],
      bcc: [],
      subject: "WIP draft",
      textBody: "draft body",
      htmlBody: null,
      inReplyTo: null,
      references: null,
      attachments: [],
    });
    const drafts = await mock.listMessages(3, 100, 0);
    const draft = drafts.find((item) => item.subject === "WIP draft");
    expect(draft).toBeDefined();
    expect(draft?.isDraft).toBe(true);
    expect(draft?.folderId).toBe(3);
  });
});
