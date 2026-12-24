import { beforeEach, describe, expect, it } from "vitest";
import * as mock from "./mock";
import type { OutgoingInput } from "./types";

const baseInput: OutgoingInput = {
  accountId: 1,
  fromName: "陈琳",
  to: ["bob@example.com"],
  cc: [],
  bcc: [],
  subject: "测试",
  textBody: "正文",
  htmlBody: null,
  inReplyTo: null,
  references: null,
  attachments: [],
  scheduleAt: null,
};

describe("compose extras (mock)", () => {
  beforeEach(() => {
    mock.resetMockDb();
  });

  it("sends immediately when undo is zero", async () => {
    const result = await mock.sendMessage(baseInput, 0);
    expect(result.queuedId).toBeNull();
    const sent = await mock.listMessages(2, 10, 0);
    expect(sent.some((m) => m.subject === "测试")).toBe(true);
  });

  it("queues a message for the undo window and cancels it", async () => {
    const result = await mock.sendMessage(baseInput, 5);
    expect(result.queuedId).not.toBeNull();
    expect(result.undoSeconds).toBe(5);
    expect(await mock.cancelPendingSend(result.queuedId!)).toBe(true);
    expect(await mock.cancelPendingSend(result.queuedId!)).toBe(false);
    expect((await mock.listMessages(2, 10, 0)).some((m) => m.subject === "测试")).toBe(false);
  });

  it("round-trips signatures, templates and undo seconds", async () => {
    await mock.setComposeSettings({
      signatures: [{ id: "s1", name: "正式", text: "此致\n陈琳" }],
      templates: [{ id: "t1", name: "周报", subject: "周报", body: "本周进展：" }],
      defaultSignatureId: "s1",
      undoSeconds: 10,
    });
    const settings = await mock.getComposeSettings();
    expect(settings.undoSeconds).toBe(10);
    expect(settings.defaultSignatureId).toBe("s1");
    expect(settings.signatures[0].text).toContain("此致");
    expect(settings.templates[0].subject).toBe("周报");
  });

  it("lists local contacts deduplicated by address", async () => {
    const contacts = await mock.listContacts(50);
    expect(contacts.length).toBeGreaterThan(5);
    expect(contacts.some(([, addr]) => addr === "qiming.chen@senara.example")).toBe(true);
    expect(contacts.every(([, addr]) => addr.includes("@"))).toBe(true);
    const addresses = contacts.map(([, addr]) => addr.toLowerCase());
    expect(new Set(addresses).size).toBe(addresses.length);
  });
});
