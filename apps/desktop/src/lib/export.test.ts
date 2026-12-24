import { beforeEach, describe, expect, it } from "vitest";
import * as mock from "./mock";

const decode = (base64: string) =>
  new TextDecoder().decode(Uint8Array.from(atob(base64), (ch) => ch.charCodeAt(0)));

describe("message export (mock)", () => {
  beforeEach(() => {
    mock.resetMockDb();
  });

  it("exports eml, html and md with base64 payloads", async () => {
    const eml = await mock.exportMessage(1, "eml");
    expect(eml.filename.endsWith(".eml")).toBe(true);
    expect(eml.mime).toBe("message/rfc822");
    expect(decode(eml.dataBase64)).toContain("Subject:");
    expect(decode(eml.dataBase64)).toContain("qiming.chen@senara.example");

    const html = await mock.exportMessage(1, "html");
    expect(html.filename.endsWith(".html")).toBe(true);
    expect(decode(html.dataBase64)).toContain("<!doctype html>");

    const md = await mock.exportMessage(1, "md");
    expect(md.filename.endsWith(".md")).toBe(true);
    expect(decode(md.dataBase64)).toContain("# Q4 季度经营分析会");
  });

  it("rejects unknown message ids", async () => {
    await expect(mock.exportMessage(99999, "eml")).rejects.toThrow("邮件不存在");
  });
});
