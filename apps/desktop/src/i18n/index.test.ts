import { describe, expect, it } from "vitest";
import { createTranslator, detectLocale } from "./index";

describe("i18n", () => {
  it("follows the system language: zh* → zh-CN", () => {
    expect(detectLocale("zh-CN")).toBe("zh-CN");
    expect(detectLocale("zh-Hans")).toBe("zh-CN");
    expect(detectLocale("zh-TW")).toBe("zh-CN");
  });

  it("falls back to en-US for non-Chinese locales", () => {
    expect(detectLocale("en-US")).toBe("en-US");
    expect(detectLocale("de-DE")).toBe("en-US");
    expect(detectLocale("")).toBe("en-US");
  });

  it("translates core labels in both locales", () => {
    const zh = createTranslator("zh-CN");
    const en = createTranslator("en-US");
    expect(zh("nav.inbox")).toBe("收件箱");
    expect(en("nav.inbox")).toBe("Inbox");
    expect(zh("settings.languageValue")).toBe("跟随系统");
    expect(en("settings.languageValue")).toBe("Follow system");
  });
});
