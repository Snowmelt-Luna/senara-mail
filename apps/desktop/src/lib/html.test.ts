import { describe, expect, it } from "vitest";
import {
  buildEmailDocument,
  escapeHtml,
  isRemoteUrl,
  normalizeCid,
  stripTags,
  TRANSPARENT_PIXEL,
} from "./html";

const baseOptions = {
  htmlClean: null as string | null,
  textPlain: null as string | null,
  allowRemoteImages: false,
  cidMap: {},
  plainMode: false,
};

describe("html helpers", () => {
  it("detects remote urls only for http(s) and protocol-relative sources", () => {
    expect(isRemoteUrl("https://tracker.example/p.gif")).toBe(true);
    expect(isRemoteUrl("http://example.com/a.png")).toBe(true);
    expect(isRemoteUrl("//cdn.example.com/a.png")).toBe(true);
    expect(isRemoteUrl("data:image/png;base64,AAAA")).toBe(false);
    expect(isRemoteUrl("cid:logo@x")).toBe(false);
  });

  it("normalises cid references", () => {
    expect(normalizeCid("cid:logo@x")).toBe("logo@x");
    expect(normalizeCid("<Logo@X>")).toBe("logo@x");
  });

  it("escapes plain text", () => {
    expect(escapeHtml(`<b>& "x" 'y'</b>`)).toBe(
      "&lt;b&gt;&amp; &quot;x&quot; &#39;y&#39;&lt;/b&gt;",
    );
  });

  it("strips tags and decodes basic entities", () => {
    expect(stripTags("<p>Hello&nbsp;<b>world</b></p>")).toBe("Hello world");
  });
});

describe("buildEmailDocument", () => {
  it("blocks remote images by default and counts them", () => {
    const clean = `<p>Hi</p><img src="https://tracker.example/open.gif" alt=""><img src="https://cdn.example/a.png">`;
    const blocked = buildEmailDocument({ ...baseOptions, htmlClean: clean });
    expect(blocked.blockedRemote).toBe(2);
    expect(blocked.html).toContain('<img data-senara-blocked="1"');
    expect(blocked.html).not.toContain("https://tracker.example");
    expect(blocked.html).toContain(TRANSPARENT_PIXEL);

    const allowed = buildEmailDocument({
      ...baseOptions,
      htmlClean: clean,
      allowRemoteImages: true,
    });
    expect(allowed.blockedRemote).toBe(0);
    expect(allowed.html).toContain("https://tracker.example/open.gif");
    expect(allowed.html).not.toContain('<img data-senara-blocked');
  });

  it("strips srcset so remote images cannot sneak past the src check", () => {
    const clean = `<img src="cid:logo@x" srcset="https://evil.example/x.png 2x">`;
    const doc = buildEmailDocument({
      ...baseOptions,
      htmlClean: clean,
      cidMap: { "logo@x": "data:image/png;base64,AAAA" },
    });
    expect(doc.html).not.toContain("srcset");
    expect(doc.html).not.toContain("evil.example");
    expect(doc.html).toContain("data:image/png;base64,AAAA");
  });

  it("resolves cid images against inline attachments", () => {
    const clean = `<p><img src="cid:logo@x" alt="logo"></p>`;
    const doc = buildEmailDocument({
      ...baseOptions,
      htmlClean: clean,
      cidMap: { "LOGO@X": "data:image/png;base64,BBBB" },
    });
    expect(doc.html).toContain('src="data:image/png;base64,BBBB"');
    expect(doc.blockedRemote).toBe(0);
  });

  it("replaces unknown cid images with a transparent pixel", () => {
    const doc = buildEmailDocument({
      ...baseOptions,
      htmlClean: `<img src="cid:missing@x">`,
    });
    expect(doc.html).toContain(TRANSPARENT_PIXEL);
    expect(doc.html).not.toContain("cid:missing@x");
  });

  it("renders plain text when there is no HTML or in plain mode", () => {
    const plain = buildEmailDocument({
      ...baseOptions,
      textPlain: "Hello <world>\nline 2",
    });
    expect(plain.html).toContain("senara-plain");
    expect(plain.html).toContain("Hello &lt;world&gt;");
    expect(plain.html).not.toContain("<world>");

    const forced = buildEmailDocument({
      ...baseOptions,
      htmlClean: "<p>HTML body</p>",
      textPlain: "text body",
      plainMode: true,
    });
    expect(forced.html).toContain("text body");
    expect(forced.html).not.toContain("<p>HTML body</p>");
  });

  it("falls back to text extracted from sanitized HTML when plain text is missing", () => {
    const doc = buildEmailDocument({
      ...baseOptions,
      htmlClean: "<p>Only <b>HTML</b></p>",
      plainMode: true,
    });
    expect(doc.html).toContain("senara-plain");
    expect(doc.html).toContain("Only HTML");
    expect(doc.html).not.toContain("<p>Only");
    expect(doc.html).not.toContain("<b>HTML</b>");
  });
});
