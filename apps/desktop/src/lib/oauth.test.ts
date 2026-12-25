import { describe, expect, it } from "vitest";
import * as mock from "./mock";

describe("oauth sign-in (mock backend)", () => {
  it("lists Gmail and Microsoft as ready providers", async () => {
    const providers = await mock.oauthProviders();
    expect(providers.map((provider) => provider.id)).toEqual(["google", "microsoft"]);
    expect(providers.every((provider) => provider.configured)).toBe(true);
    expect(providers[0].descriptionZh).toContain("Google");
  });

  it("creates an OAuth account for Google and reuses it on repeat sign-in", async () => {
    const first = await mock.startOAuthLogin("google");
    expect(first.authKind).toBe("oauth2");
    expect(first.oauthProvider).toBe("google");
    expect(first.email).toBe("lin.chen@gmail.com");
    expect(first.imapHost).toBe("imap.gmail.com");
    expect(first.smtpHost).toBe("smtp.gmail.com");

    const again = await mock.startOAuthLogin("google");
    expect(again.id).toBe(first.id);
    const accounts = await mock.listAccounts();
    expect(accounts.filter((account) => account.email === first.email)).toHaveLength(1);
  });

  it("creates a Microsoft account with Outlook / Microsoft 365 endpoints", async () => {
    const account = await mock.startOAuthLogin("microsoft");
    expect(account.authKind).toBe("oauth2");
    expect(account.oauthProvider).toBe("microsoft");
    expect(account.provider).toBe("outlook");
    expect(account.imapHost).toBe("outlook.office365.com");
    expect(account.smtpHost).toBe("smtp.office365.com");
    expect(account.smtpPort).toBe(587);
    expect(account.smtpTls).toBe("starttls");
  });

  it("rejects unknown providers and non-OAuth re-authorisation", async () => {
    await expect(mock.startOAuthLogin("yahoo")).rejects.toThrow("不支持的登录服务商");
    const accounts = await mock.listAccounts();
    const passwordAccount = accounts.find((account) => account.authKind === "password");
    expect(passwordAccount).toBeTruthy();
    await expect(mock.reauthOAuth(passwordAccount!.id)).rejects.toThrow("无需 OAuth");
  });

  it("re-authorises an OAuth account in place", async () => {
    const account = await mock.startOAuthLogin("google");
    const refreshed = await mock.reauthOAuth(account.id);
    expect(refreshed.id).toBe(account.id);
    expect(refreshed.authKind).toBe("oauth2");
    const accounts = await mock.listAccounts();
    expect(accounts.find((item) => item.id === account.id)?.updatedAt).toBeGreaterThanOrEqual(
      account.updatedAt,
    );
  });

  it("stores and clears per-user OAuth client overrides", async () => {
    const initial = await mock.getOAuthConfig();
    expect(initial.googleReady).toBe(false);
    expect(initial.microsoftReady).toBe(false);

    const saved = await mock.setOAuthConfig({
      googleClientId: "  my-client.apps.googleusercontent.com ",
      googleClientSecret: "secret",
      microsoftClientId: "ms-client",
    });
    expect(saved.googleClientId).toBe("my-client.apps.googleusercontent.com");
    expect(saved.googleReady).toBe(true);
    expect(saved.microsoftReady).toBe(true);

    const cleared = await mock.setOAuthConfig({
      googleClientId: "",
      googleClientSecret: "",
      microsoftClientId: "",
    });
    expect(cleared.googleReady).toBe(false);
    expect(cleared.microsoftReady).toBe(false);
  });
});
