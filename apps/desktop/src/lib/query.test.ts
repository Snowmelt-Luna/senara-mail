import { beforeEach, describe, expect, it } from "vitest";
import * as mock from "./mock";
import { parseDateToUnix, parseSearchQuery, tokenizeQuery } from "./query";

describe("search query syntax (mock mirrors Rust)", () => {
  it("tokenizes quoted values", () => {
    expect(tokenizeQuery('subject:"Q4 报告" from:alice  budget')).toEqual([
      "subject:Q4 报告",
      "from:alice",
      "budget",
    ]);
    expect(tokenizeQuery("   ")).toEqual([]);
  });

  it("parses structured filters into fields", () => {
    const parsed = parseSearchQuery(
      '季度报告 from:Alice to:bob subject:"Q4 经营" has:attachments is:unread since:2026-12-01 before:2026-12-31',
    );
    expect(parsed.terms).toEqual(["季度报告"]);
    expect(parsed.from).toEqual(["alice"]);
    expect(parsed.to).toEqual(["bob"]);
    expect(parsed.subject).toEqual(["q4 经营"]);
    expect(parsed.hasAttachments).toBe(true);
    expect(parsed.isRead).toBe(false);
    expect(parsed.since).toBe(1_796_083_200);
    expect(parsed.before).toBe(1_798_675_200);
  });

  it("keeps unknown or malformed filters as free terms", () => {
    const parsed = parseSearchQuery(
      "has:image is:weird since:2026-02-30 since:2026-13-01 from:",
    );
    expect(parsed.hasAttachments).toBe(false);
    expect(parsed.isRead).toBeUndefined();
    expect(parsed.since).toBeUndefined();
    expect(parsed.terms).toHaveLength(5);
  });

  it("validates dates strictly in UTC", () => {
    expect(parseDateToUnix("1970-01-01")).toBe(0);
    expect(parseDateToUnix("2026-12-24")).toBe(1_798_070_400);
    expect(parseDateToUnix("2024-02-29")).toBe(1_709_164_800);
    expect(parseDateToUnix("2026-02-29")).toBeUndefined();
    expect(parseDateToUnix("26-12-01")).toBeUndefined();
  });
});

describe("mock backend supports the search syntax", () => {
  beforeEach(() => {
    mock.resetMockDb();
  });

  it("filters by sender, attachments, flags and dates", async () => {
    const fromQiming = await mock.searchMessages("from:qiming", 1);
    expect(fromQiming.length).toBeGreaterThan(0);
    expect(fromQiming.every((m) => m.fromAddr.includes("qiming"))).toBe(true);

    const withAttachments = await mock.searchMessages("has:attachments", 1);
    expect(withAttachments.length).toBeGreaterThan(0);
    expect(withAttachments.every((m) => m.hasAttachments)).toBe(true);

    const unread = await mock.searchMessages("is:unread", 1);
    expect(unread.length).toBeGreaterThan(0);
    expect(unread.every((m) => !m.isRead)).toBe(true);
    expect(unread.length).toBeLessThan(40);

    const since = await mock.searchMessages("since:2026-12-23 subject:季度", 1);
    expect(since.length).toBeGreaterThan(0);
    expect(since.every((m) => m.dateTs >= 1_797_984_000)).toBe(true);

    const before = await mock.searchMessages("before:2026-12-24 from:qiming", 1);
    expect(before.every((m) => m.dateTs < 1_798_070_400)).toBe(true);
  });

  it("offers Gmail and iCloud app-password presets and flags Outlook as unsupported", async () => {
    const presets = await mock.providerPresets();
    const ids = presets.map((preset) => preset.id);
    expect(ids).toEqual(["qq", "net163", "net126", "gmail", "icloud", "generic"]);
    const icloud = presets.find((preset) => preset.id === "icloud");
    expect(icloud?.smtpPort).toBe(587);
    expect(icloud?.smtpTls).toBe("starttls");
    const gmail = await mock.guessProvider("someone@gmail.com");
    expect(gmail.id).toBe("gmail");
    expect(gmail.imapHost).toBe("imap.gmail.com");
    const icloudGuess = await mock.guessProvider("someone@me.com");
    expect(icloudGuess.id).toBe("icloud");
    const outlook = await mock.guessProvider("someone@outlook.com");
    expect(outlook.id).toBe("generic");
  });

  it("reports unread counts per folder excluding spam/trash/drafts", async () => {
    const counts = await mock.unreadCounts();
    const inbox = counts.find((row) => row.folderId === 1);
    expect(inbox?.unread).toBe(5);
    expect(counts.some((row) => [2, 3, 4].includes(row.folderId))).toBe(false);
  });
});
