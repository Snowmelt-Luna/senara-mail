import { describe, expect, it } from "vitest";
import type { Message } from "./types";
import {
  findThread,
  groupThreads,
  normalizeSubject,
  stripAngles,
  threadKey,
} from "./threads";

const BASE_TS = 1_798_070_400; // 2026-12-24 00:00 UTC

function msg(overrides: Partial<Message> & { id: number }): Message {
  return {
    accountId: 1,
    folderId: 1,
    uid: overrides.id,
    messageId: null,
    inReplyTo: null,
    references: null,
    threadId: null,
    subject: "",
    fromName: "Alice",
    fromAddr: "alice@example.com",
    toAddrs: ["lin@senara.example"],
    ccAddrs: [],
    dateTs: BASE_TS - overrides.id * 100,
    internalDate: BASE_TS - overrides.id * 100,
    size: 1024,
    snippet: "",
    hasAttachments: false,
    isRead: true,
    isStarred: false,
    isAnswered: false,
    isDraft: false,
    isDeleted: false,
    flags: [],
    bodyFetched: true,
    ...overrides,
  };
}

describe("subject normalisation", () => {
  it("strips repeated reply / forward prefixes in both languages", () => {
    expect(normalizeSubject("Re: 季度报告")).toBe("季度报告");
    expect(normalizeSubject("RE: Fwd: 季度报告")).toBe("季度报告");
    expect(normalizeSubject("回复：转发: Re: 季度报告")).toBe("季度报告");
    expect(normalizeSubject("答复:  Re:  Quarterly   Report ")).toBe(
      "quarterly report",
    );
    expect(normalizeSubject("季度报告")).toBe("季度报告");
  });

  it("strips angle brackets around message ids", () => {
    expect(stripAngles(" <abc@example.com> ")).toBe("abc@example.com");
    expect(stripAngles("<<abc@example.com>>")).toBe("abc@example.com");
    expect(stripAngles("abc@example.com")).toBe("abc@example.com");
  });
});

describe("conversation grouping", () => {
  it("groups a reply chain through References / In-Reply-To ids", () => {
    const root = msg({
      id: 1,
      messageId: "<root@example.com>",
      subject: "季度报告",
    });
    const reply = msg({
      id: 2,
      messageId: "<reply@example.com>",
      inReplyTo: "<root@example.com>",
      references: "<root@example.com>",
      subject: "Re: 季度报告",
      fromName: "Bob",
      isRead: false,
      dateTs: BASE_TS - 50,
    });
    const replyToReply = msg({
      id: 3,
      messageId: "<reply2@example.com>",
      inReplyTo: "<reply@example.com>",
      references: "root@example.com <reply@example.com>",
      subject: "RE: 季度报告",
      fromName: "Alice",
      dateTs: BASE_TS - 10,
    });

    const threads = groupThreads([root, reply, replyToReply]);
    expect(threads).toHaveLength(1);
    const thread = threads[0];
    expect(thread.key).toBe("root@example.com");
    expect(thread.count).toBe(3);
    expect(thread.latest.id).toBe(3);
    expect(thread.messages.map((item) => item.id)).toEqual([3, 2, 1]);
    expect(thread.unreadCount).toBe(1);
    expect(thread.participants).toEqual(["Alice", "Bob"]);
    expect(findThread(threads, 2)?.key).toBe("root@example.com");
    expect(findThread(threads, 99)).toBeNull();
  });

  it("groups replies whose root is missing from the current list", () => {
    const first = msg({
      id: 10,
      messageId: "<a@example.com>",
      inReplyTo: "<missing-root@example.com>",
      subject: "Re: 合同",
    });
    const second = msg({
      id: 11,
      messageId: "<b@example.com>",
      inReplyTo: "<missing-root@example.com>",
      subject: "Re: 合同",
    });
    const threads = groupThreads([first, second]);
    expect(threads).toHaveLength(1);
    expect(threads[0].key).toBe("missing-root@example.com");
    expect(threads[0].count).toBe(2);
  });

  it("walks In-Reply-To up to a root message present in the list", () => {
    const root = msg({ id: 20, messageId: "<r20@example.com>", subject: "预算" });
    // A reply whose References header is missing but points at the list root.
    const reply = msg({
      id: 21,
      messageId: "<r21@example.com>",
      inReplyTo: "<r20@example.com>",
      subject: "Re: 预算",
      dateTs: BASE_TS - 5,
    });
    const threads = groupThreads([root, reply]);
    expect(threads).toHaveLength(1);
    expect(threads[0].count).toBe(2);
    expect(threads[0].latest.id).toBe(21);
    expect(threadKey(reply)).toBe("r20@example.com");
  });

  it("falls back to the normalised subject when no ids are available", () => {
    const one = msg({ id: 30, subject: "周报模板", fromName: "周予安" });
    const two = msg({ id: 31, subject: "Re: 周报模板", fromName: "陈琳" });
    const three = msg({ id: 32, subject: "Fwd: 回复：周报模板", fromName: "陈琳" });
    const other = msg({ id: 33, subject: "合同修订稿" });

    const threads = groupThreads([one, two, three, other]);
    expect(threads).toHaveLength(2);
    expect(threads[0].key).toBe("subject:周报模板");
    expect(threads[0].count).toBe(3);
    expect(threads[0].participants).toEqual(["周予安", "陈琳"]);
    expect(threads[1].count).toBe(1);
  });

  it("keeps a message without ids or subject as its own conversation", () => {
    const lone = msg({ id: 40, subject: "", fromAddr: "noreply@example.com", fromName: "" });
    const threads = groupThreads([lone]);
    expect(threads).toHaveLength(1);
    expect(threads[0].key).toBe("message:40");
    expect(threads[0].participants).toEqual(["noreply@example.com"]);
  });

  it("aggregates starred / attachment flags across the thread", () => {
    const root = msg({ id: 50, messageId: "<t50@example.com>", subject: "材料" });
    const reply = msg({
      id: 51,
      messageId: "<t51@example.com>",
      inReplyTo: "<t50@example.com>",
      subject: "Re: 材料",
      isStarred: true,
      hasAttachments: true,
    });
    const [thread] = groupThreads([reply, root]);
    expect(thread.count).toBe(2);
    expect(thread.hasStarred).toBe(true);
    expect(thread.hasAttachments).toBe(true);
    expect(thread.latest.id).toBe(50);
  });

  it("uses persistent thread ids to group messages across folders", () => {
    const inbox = msg({ id: 60, folderId: 1, threadId: 7, subject: "合同修订稿" });
    const sent = msg({
      id: 61,
      folderId: 2,
      threadId: 7,
      subject: "Re: 合同修订稿",
      dateTs: BASE_TS - 5900,
    });
    const [thread] = groupThreads([sent, inbox]);
    expect(thread.key).toBe("thread:7");
    expect(thread.count).toBe(2);
    expect(thread.messages.map((item) => item.folderId)).toEqual([2, 1]);
  });
});
