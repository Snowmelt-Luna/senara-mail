import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { createTranslator } from "../i18n";
import { TRANSPARENT_PIXEL } from "../lib/html";
import type { Attachment, Message } from "../lib/types";
import { MessageList } from "./MessageList";
import { ReadingPane } from "./ReadingPane";

const t = createTranslator("zh-CN");

const message: Message = {
  id: 7,
  accountId: 1,
  folderId: 1,
  uid: 7,
  messageId: "<m7@example.com>",
  inReplyTo: null,
  references: null,
  threadId: null,
  subject: "季度经营分析会",
  fromName: "陈启明",
  fromAddr: "qiming@senara.example",
  toAddrs: ["lin.chen@senara.example"],
  ccAddrs: [],
  dateTs: 1798070400,
  internalDate: 1798070400,
  size: 2048,
  snippet: "材料初稿",
  hasAttachments: true,
  isRead: false,
  isStarred: false,
  isAnswered: false,
  isDraft: false,
  isDeleted: false,
  flags: [],
  bodyFetched: true,
};

const attachment: Attachment = {
  id: 1,
  messageId: 7,
  filename: "report.pdf",
  contentType: "application/pdf",
  size: 184_320,
  sha256: "abc",
  contentId: null,
  isInline: false,
};

describe("ReadingPane", () => {
  const baseProps = {
    t,
    locale: "zh-CN",
    message,
    body: {
      messageId: 7,
      textPlain: "纯文本正文",
      htmlRaw: "",
      htmlClean:
        '<p>正文内容</p><img src="https://tracker.example/open.gif"><img src="cid:logo@x">',
      fetchedAt: 1,
    },
    loading: false,
    error: null,
    attachments: [attachment],
    cidMap: { "logo@x": "data:image/png;base64,AAAA" },
    onToggleStar: () => {},
    onSetRead: () => {},
    onReply: () => {},
    onReplyAll: () => {},
    onForward: () => {},
    onOpenExternal: () => {},
    onRetry: () => {},
  };

  it("renders an empty hint when no message is selected", () => {
    const html = renderToStaticMarkup(
      <ReadingPane {...baseProps} message={null} />,
    );
    expect(html).toContain("选择一封邮件开始阅读");
  });

  it("renders sanitized HTML in a sandboxed iframe and blocks remote images", () => {
    const html = renderToStaticMarkup(<ReadingPane {...baseProps} />);
    expect(html).toContain('sandbox="allow-same-origin"');
    expect(html).toContain("已阻止 1 张远程图片");
    expect(html).toContain("显示图片");
    // The remote tracker must be replaced by the transparent pixel, the cid
    // image resolved to the inline data URL.
    expect(html).toContain(TRANSPARENT_PIXEL);
    expect(html).toContain("data:image/png;base64,AAAA");
    expect(html).not.toContain("tracker.example");
    // Header metadata + attachments.
    expect(html).toContain("陈启明");
    expect(html).toContain("季度经营分析会");
    expect(html).toContain("report.pdf");
    expect(html).toContain("180 KB");
    expect(html).toContain("纯文本");
  });

  it("shows the error state with a retry button", () => {
    const html = renderToStaticMarkup(
      <ReadingPane {...baseProps} body={null} error="连接失败" />,
    );
    expect(html).toContain("正文加载失败");
    expect(html).toContain("连接失败");
    expect(html).toContain("重试");
  });

  it("renders a conversation strip when the message belongs to a thread", () => {
    const reply: Message = {
      ...message,
      id: 9,
      messageId: "<m9@example.com>",
      inReplyTo: "<m7@example.com>",
      subject: "Re: 季度经营分析会",
      fromName: "周予安",
      fromAddr: "yuan.zhou@senara.example",
      isRead: true,
    };
    const html = renderToStaticMarkup(
      <ReadingPane
        {...baseProps}
        threadMessages={[reply, message]}
        onSelectThreadMessage={() => {}}
      />,
    );
    expect(html).toContain('data-testid="thread-strip"');
    expect(html).toContain("会话 · 2 封");
    expect(html).toContain("周予安");
    expect(html).toContain("切换这封会话里的其他邮件");
  });
});

describe("MessageList", () => {
  it("shows the empty hint when there are no messages", () => {
    const html = renderToStaticMarkup(
      <MessageList
        t={t}
        locale="zh-CN"
        messages={[]}
        selectedMessageId={null}
        emptyText="这个文件夹是空的"
        onSelect={() => {}}
        onToggleStar={() => {}}
      />,
    );
    expect(html).toContain("这个文件夹是空的");
  });

  it("renders rows with sender, subject, unread marker and star state", () => {
    const html = renderToStaticMarkup(
      <MessageList
        t={t}
        locale="zh-CN"
        messages={[message, { ...message, id: 8, messageId: "<m8@example.com>", subject: "第二封", isRead: true, isStarred: true }]}
        selectedMessageId={7}
        emptyText="空"
        onSelect={() => {}}
        onToggleStar={() => {}}
      />,
    );
    expect(html).toContain("季度经营分析会");
    expect(html).toContain("第二封");
    expect(html).toContain("陈启明");
    expect(html).toContain('aria-current="true"');
    expect(html).toContain('aria-label="取消星标"');
    expect(html).toContain('aria-label="加星标"');
  });

  it("collapses a conversation into one row with a count badge and participants", () => {
    const root: Message = {
      ...message,
      id: 7,
      messageId: "<root@example.com>",
      subject: "季度经营分析会",
      fromName: "陈启明",
    };
    const reply: Message = {
      ...message,
      id: 8,
      messageId: "<reply@example.com>",
      inReplyTo: "<root@example.com>",
      references: "<root@example.com>",
      subject: "Re: 季度经营分析会",
      fromName: "周予安",
      fromAddr: "yuan.zhou@senara.example",
      isRead: true,
    };
    const html = renderToStaticMarkup(
      <MessageList
        t={t}
        locale="zh-CN"
        messages={[reply, root]}
        selectedMessageId={7}
        emptyText="空"
        onSelect={() => {}}
        onToggleStar={() => {}}
      />,
    );
    expect(html.match(/role="button"/g)?.length).toBe(1);
    expect(html).toContain('title="2 封"');
    expect(html).toContain("周予安、陈启明");
    expect(html).toContain('aria-current="true"');
  });
});
