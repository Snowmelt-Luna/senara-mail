//! Built-in provider presets for the mailbox providers supported in V1,
//! plus the generic "custom IMAP" fallback.
//!
//! V1 deliberately uses the classic authorisation-code / app-password route
//! with IMAP/SMTP and ships **no OAuth client id**: QQ / 163 / 126 need a
//! 16-character authorisation code, Gmail and iCloud need an app-specific
//! password (both require 2FA). Outlook.com / Microsoft 365 personal accounts
//! no longer accept basic auth on IMAP/SMTP and therefore need OAuth, which
//! is out of scope for V1.

/// Well-known mailbox providers with ready-made IMAP/SMTP endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderPreset {
    Qq,
    Net163,
    Net126,
    Gmail,
    Icloud,
    Generic,
}

/// Transport security expected by a preset endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndpointTls {
    /// TLS from the first byte (ports 993 / 465).
    Implicit,
    /// Plaintext greeting upgraded with `STARTTLS` (port 587 / 143).
    StartTls,
}

/// One server endpoint (host + port + transport security).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerEndpoint {
    pub host: &'static str,
    pub port: u16,
    pub tls: EndpointTls,
}

/// Human-facing metadata + endpoints for a provider preset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderInfo {
    pub preset: ProviderPreset,
    pub label_zh: &'static str,
    pub label_en: &'static str,
    pub imap: ServerEndpoint,
    pub smtp: ServerEndpoint,
    /// Short instruction about what credential to enter (authorisation code etc.).
    pub auth_note_zh: &'static str,
    pub auth_note_en: &'static str,
}

const GENERIC_ENDPOINT: ServerEndpoint = ServerEndpoint {
    host: "",
    port: 993,
    tls: EndpointTls::Implicit,
};

impl ProviderPreset {
    /// Every preset offered by the "add account" wizard, in display order.
    pub const ALL: [ProviderPreset; 6] = [
        ProviderPreset::Qq,
        ProviderPreset::Net163,
        ProviderPreset::Net126,
        ProviderPreset::Gmail,
        ProviderPreset::Icloud,
        ProviderPreset::Generic,
    ];

    /// Endpoints, labels and auth guidance for this preset.
    pub fn info(self) -> ProviderInfo {
        match self {
            ProviderPreset::Qq => ProviderInfo {
                preset: self,
                label_zh: "QQ 邮箱",
                label_en: "QQ Mail",
                imap: ServerEndpoint {
                    host: "imap.qq.com",
                    port: 993,
                    tls: EndpointTls::Implicit,
                },
                smtp: ServerEndpoint {
                    host: "smtp.qq.com",
                    port: 465,
                    tls: EndpointTls::Implicit,
                },
                auth_note_zh: "密码栏不是 QQ 密码：请在 QQ 邮箱网页版「设置 → 账号 → POP3/IMAP/SMTP」开启 IMAP 并生成 16 位授权码。",
                auth_note_en: "Use a 16-character authorisation code, not your QQ password. Enable IMAP and generate the code in QQ Mail web settings → Account → POP3/IMAP/SMTP.",
            },
            ProviderPreset::Net163 => ProviderInfo {
                preset: self,
                label_zh: "网易邮箱（163）",
                label_en: "NetEase Mail (163)",
                imap: ServerEndpoint {
                    host: "imap.163.com",
                    port: 993,
                    tls: EndpointTls::Implicit,
                },
                smtp: ServerEndpoint {
                    host: "smtp.163.com",
                    port: 465,
                    tls: EndpointTls::Implicit,
                },
                auth_note_zh: "密码栏请填授权码：在 163 邮箱网页版「设置 → POP3/SMTP/IMAP」开启 IMAP 服务并生成授权码。",
                auth_note_en: "Use an authorisation code. Enable IMAP in the 163 web settings → POP3/SMTP/IMAP and generate the code.",
            },
            ProviderPreset::Net126 => ProviderInfo {
                preset: self,
                label_zh: "网易邮箱（126）",
                label_en: "NetEase Mail (126)",
                imap: ServerEndpoint {
                    host: "imap.126.com",
                    port: 993,
                    tls: EndpointTls::Implicit,
                },
                smtp: ServerEndpoint {
                    host: "smtp.126.com",
                    port: 465,
                    tls: EndpointTls::Implicit,
                },
                auth_note_zh: "密码栏请填授权码：在 126 邮箱网页版「设置 → POP3/SMTP/IMAP」开启 IMAP 服务并生成授权码。",
                auth_note_en: "Use an authorisation code. Enable IMAP in the 126 web settings → POP3/SMTP/IMAP and generate the code.",
            },
            ProviderPreset::Gmail => ProviderInfo {
                preset: self,
                label_zh: "Gmail（应用专用密码）",
                label_en: "Gmail (app password)",
                imap: ServerEndpoint {
                    host: "imap.gmail.com",
                    port: 993,
                    tls: EndpointTls::Implicit,
                },
                smtp: ServerEndpoint {
                    host: "smtp.gmail.com",
                    port: 465,
                    tls: EndpointTls::Implicit,
                },
                auth_note_zh: "密码栏请填 16 位应用专用密码：先在 Google 账号「安全性」开启两步验证，再进入「应用专用密码」生成；不要填写 Google 登录密码。",
                auth_note_en: "Use a 16-character app password, not your Google password: enable 2-Step Verification in your Google Account, then create one under App passwords.",
            },
            ProviderPreset::Icloud => ProviderInfo {
                preset: self,
                label_zh: "iCloud 邮箱（应用专用密码）",
                label_en: "iCloud Mail (app password)",
                imap: ServerEndpoint {
                    host: "imap.mail.me.com",
                    port: 993,
                    tls: EndpointTls::Implicit,
                },
                smtp: ServerEndpoint {
                    host: "smtp.mail.me.com",
                    port: 587,
                    tls: EndpointTls::StartTls,
                },
                auth_note_zh: "密码栏请填 App 专用密码：在 Apple 账户「登录与安全 → App 专用密码」生成；需先开启双重认证。",
                auth_note_en: "Use an app-specific password from your Apple Account (Sign-In and Security → App-Specific Passwords); two-factor authentication is required.",
            },
            ProviderPreset::Generic => ProviderInfo {
                preset: self,
                label_zh: "其他 / 企业邮箱（IMAP）",
                label_en: "Other / Custom IMAP",
                imap: GENERIC_ENDPOINT,
                smtp: GENERIC_ENDPOINT,
                auth_note_zh: "填写邮箱服务商提供的 IMAP 服务器地址与端口；若服务商要求授权码或应用专用密码，请勿填写登录密码。",
                auth_note_en: "Enter the IMAP server address and port provided by your mail host; use an app password when required.",
            },
        }
    }

    /// Guess a preset from the email address domain, defaulting to [`ProviderPreset::Generic`].
    pub fn guess_from_email(email: &str) -> ProviderPreset {
        let Some((_, domain)) = email.rsplit_once('@') else {
            return ProviderPreset::Generic;
        };
        match domain.trim().to_ascii_lowercase().as_str() {
            "qq.com" | "foxmail.com" => ProviderPreset::Qq,
            "163.com" => ProviderPreset::Net163,
            "126.com" => ProviderPreset::Net126,
            "gmail.com" | "googlemail.com" => ProviderPreset::Gmail,
            "icloud.com" | "me.com" | "mac.com" => ProviderPreset::Icloud,
            _ => ProviderPreset::Generic,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EndpointTls, ProviderPreset, ServerEndpoint};

    #[test]
    fn guesses_presets_from_common_domains() {
        assert_eq!(
            ProviderPreset::guess_from_email("someone@qq.com"),
            ProviderPreset::Qq
        );
        assert_eq!(
            ProviderPreset::guess_from_email("someone@FoxMail.com"),
            ProviderPreset::Qq
        );
        assert_eq!(
            ProviderPreset::guess_from_email("someone@163.com"),
            ProviderPreset::Net163
        );
        assert_eq!(
            ProviderPreset::guess_from_email("someone@126.com"),
            ProviderPreset::Net126
        );
        assert_eq!(
            ProviderPreset::guess_from_email("someone@gmail.com"),
            ProviderPreset::Gmail
        );
        assert_eq!(
            ProviderPreset::guess_from_email("someone@googlemail.com"),
            ProviderPreset::Gmail
        );
        assert_eq!(
            ProviderPreset::guess_from_email("someone@icloud.com"),
            ProviderPreset::Icloud
        );
        assert_eq!(
            ProviderPreset::guess_from_email("someone@me.com"),
            ProviderPreset::Icloud
        );
        assert_eq!(
            ProviderPreset::guess_from_email("someone@corp.example.com"),
            ProviderPreset::Generic
        );
        assert_eq!(
            ProviderPreset::guess_from_email("not-an-email"),
            ProviderPreset::Generic
        );
    }

    #[test]
    fn presets_carry_expected_endpoints() {
        let qq = ProviderPreset::Qq.info();
        assert_eq!(
            qq.imap,
            ServerEndpoint {
                host: "imap.qq.com",
                port: 993,
                tls: EndpointTls::Implicit
            }
        );
        assert_eq!(
            qq.smtp,
            ServerEndpoint {
                host: "smtp.qq.com",
                port: 465,
                tls: EndpointTls::Implicit
            }
        );

        let net163 = ProviderPreset::Net163.info();
        assert_eq!(net163.imap.host, "imap.163.com");
        assert_eq!(net163.smtp.host, "smtp.163.com");

        let net126 = ProviderPreset::Net126.info();
        assert_eq!(net126.imap.host, "imap.126.com");
        assert_eq!(net126.smtp.host, "smtp.126.com");

        let gmail = ProviderPreset::Gmail.info();
        assert_eq!(gmail.imap.host, "imap.gmail.com");
        assert_eq!(gmail.smtp.host, "smtp.gmail.com");
        assert_eq!(gmail.smtp.tls, EndpointTls::Implicit);

        let icloud = ProviderPreset::Icloud.info();
        assert_eq!(icloud.imap.host, "imap.mail.me.com");
        assert_eq!(icloud.smtp.host, "smtp.mail.me.com");
        assert_eq!(icloud.smtp.port, 587);
        assert_eq!(icloud.smtp.tls, EndpointTls::StartTls);

        let generic = ProviderPreset::Generic.info();
        assert_eq!(generic.imap.host, "");
        assert_eq!(generic.imap.port, 993);
    }

    #[test]
    fn auth_notes_mention_authorisation_code() {
        for preset in [
            ProviderPreset::Qq,
            ProviderPreset::Net163,
            ProviderPreset::Net126,
        ] {
            let info = preset.info();
            assert!(info.auth_note_zh.contains("授权码"));
            assert!(
                info.auth_note_en
                    .to_ascii_lowercase()
                    .contains("authorisation code")
            );
        }
    }

    #[test]
    fn app_password_presets_mention_app_passwords() {
        for preset in [ProviderPreset::Gmail, ProviderPreset::Icloud] {
            let info = preset.info();
            assert!(
                info.auth_note_zh.contains("应用专用密码")
                    || info.auth_note_zh.contains("App 专用密码")
            );
            assert!(
                info.auth_note_en.to_ascii_lowercase().contains("app"),
                "{}",
                info.auth_note_en
            );
        }
    }
}
