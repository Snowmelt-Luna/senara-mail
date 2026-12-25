import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { createTranslator } from "../i18n";
import type { Account } from "../lib/types";
import { AccountWizard } from "./AccountWizard";
import { SettingsDialog } from "./SettingsDialog";

const t = createTranslator("zh-CN");
const en = createTranslator("en-US");

const oauthAccount: Account = {
  id: 9,
  email: "carol@gmail.com",
  displayName: "Carol",
  provider: "gmail",
  imapHost: "imap.gmail.com",
  imapPort: 993,
  imapTls: "implicit",
  smtpHost: "smtp.gmail.com",
  smtpPort: 465,
  smtpTls: "implicit",
  username: "carol@gmail.com",
  authKind: "oauth2",
  oauthProvider: "google",
  createdAt: 1,
  updatedAt: 1,
};

describe("AccountWizard sign-in modes", () => {
  it("renders the quick sign-in and authorisation-code tabs in Chinese", () => {
    const html = renderToStaticMarkup(
      <AccountWizard
        open
        t={t}
        locale="zh-CN"
        onClose={() => undefined}
        onSubmit={async () => oauthAccount}
        onOAuthLogin={async () => oauthAccount}
      />,
    );
    expect(html).toContain('role="tablist"');
    expect(html).toContain("快速登录");
    expect(html).toContain("授权码 / 应用密码");
    expect(html).toContain('aria-selected="true"');
    expect(html).toContain("使用系统浏览器完成授权");
    // Submit button only exists in the code tab.
    expect(html).not.toContain("测试并保存");
  });

  it("renders English labels and nothing when closed", () => {
    const html = renderToStaticMarkup(
      <AccountWizard
        open
        t={en}
        locale="en-US"
        onClose={() => undefined}
        onSubmit={async () => oauthAccount}
        onOAuthLogin={async () => oauthAccount}
      />,
    );
    expect(html).toContain("Quick sign-in");
    expect(html).toContain("Authorisation code / app password");

    const closed = renderToStaticMarkup(
      <AccountWizard
        open={false}
        t={en}
        locale="en-US"
        onClose={() => undefined}
        onSubmit={async () => oauthAccount}
        onOAuthLogin={async () => oauthAccount}
      />,
    );
    expect(closed).toBe("");
  });
});

describe("SettingsDialog OAuth surfaces", () => {
  const renderSettings = () =>
    renderToStaticMarkup(
      <SettingsDialog
        open
        closeToTray
        language="system"
        accounts={[oauthAccount]}
        folders={[]}
        t={t}
        onClose={() => undefined}
        onToggleCloseToTray={() => undefined}
        density="comfortable"
        readingWidth="normal"
        onSetAppearance={() => undefined}
        onChangeLanguage={() => undefined}
        onRemoveAccount={() => undefined}
        onReauthAccount={async () => oauthAccount}
        onQuit={() => undefined}
      />,
    );

  it("offers the OAuth applications tab and per-account re-authorisation", () => {
    const html = renderSettings();
    expect(html).toContain("OAuth 应用");
    expect(html).toContain("OAuth");
    expect(html).toContain("重新授权");
  });
});
