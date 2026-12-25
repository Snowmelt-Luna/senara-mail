"""Browser E2E smoke test for Senara Mail (demo/mock mode).

Run with the Vite dev server listening on E2E_URL (default http://127.0.0.1:1420):

    python scripts/e2e-smoke.py

Covers core user flows, keyboard shortcuts and accessibility semantics so the
M3 quality gate is reproducible without a live mail account.
"""

import os
import sys
from playwright.sync_api import sync_playwright

URL = os.environ.get("E2E_URL", "http://127.0.0.1:1420")


def main() -> int:
    errors: list[str] = []
    with sync_playwright() as p:
        browser = p.chromium.launch(headless=True)
        context = browser.new_context(locale="zh-CN", viewport={"width": 1440, "height": 900})
        page = context.new_page()
        page.on("pageerror", lambda err: errors.append(f"pageerror: {err}"))
        page.on("console", lambda msg: errors.append(f"console.error: {msg.text}") if msg.type == "error" else None)

        page.goto(URL, wait_until="networkidle", timeout=30000)
        page.wait_for_selector('[role="button"][aria-label]', timeout=15000)
        assert "Senara Mail" in page.title(), f"unexpected title: {page.title()}"
        print("✓ app boots with mock data")

        # Accessibility: conversation rows are keyboard focusable and labelled.
        rows = page.locator('[role="button"][aria-label][tabindex="0"]')
        assert rows.count() >= 5, f"expected conversation rows, got {rows.count()}"
        first_label = rows.first.get_attribute("aria-label") or ""
        assert " · " in first_label, f"row lacks accessible summary: {first_label}"
        print("✓ conversation rows expose keyboard focus and aria-label")

        # Keyboard navigation and search focus.
        page.keyboard.press("j")
        page.wait_for_timeout(200)
        page.keyboard.press("/")
        search = page.locator('input[aria-label]').first
        search.wait_for(state="visible", timeout=5000)
        assert search.evaluate("el => el === document.activeElement"), "/ did not focus search"
        search.fill("is:unread has:附件")
        page.keyboard.press("Enter")
        page.wait_for_timeout(400)
        assert page.locator('[role="button"][aria-label][tabindex="0"]').count() >= 1
        page.keyboard.press("Escape")
        page.wait_for_timeout(300)
        print("✓ keyboard shortcuts j / and search syntax work")

        # Open a threaded conversation and check the thread switcher.
        page.get_by_text("Re: Q4 季度经营分析会 · 材料与议程").first.click()
        page.wait_for_timeout(600)
        switcher = page.locator('button[aria-current="true"]')
        assert switcher.count() >= 1, "thread switcher missing active message"
        print("✓ conversation threading and reading pane work")

        # Compose via keyboard and send.
        page.keyboard.press("c")
        dialog = page.locator('[role="dialog"][aria-modal="true"]')
        dialog.wait_for(state="visible", timeout=8000)
        page.get_by_placeholder("多个地址用逗号分隔").fill("zhou.yuan@senara.example")
        page.get_by_placeholder("邮件主题").fill("E2E 冒烟测试")
        page.locator('[contenteditable="true"]').first.click()
        page.keyboard.type("这是一封自动化测试邮件。")
        page.keyboard.press("Control+Enter")
        page.wait_for_timeout(700)
        print("✓ compose dialog and keyboard send work")

        # Settings dialog accessibility.
        dialog.wait_for(state="hidden", timeout=5000)
        page.get_by_text("设置", exact=True).first.click()
        settings = page.locator('[role="dialog"][aria-modal="true"]')
        settings.wait_for(state="visible", timeout=5000)
        assert settings.locator('[role="switch"]').count() >= 1, "settings switch missing aria semantics"
        settings.get_by_role("tab", name="OAuth 应用").click()
        assert settings.locator('input[aria-label="Google Client ID"]').count() == 1
        assert settings.locator('input[aria-label="Microsoft Client ID（应用程序 ID）"]').count() == 1
        page.keyboard.press("Escape")
        settings.wait_for(state="hidden", timeout=5000)
        print("✓ settings dialog exposes switch semantics and OAuth application fields")

        # Browser OAuth quick sign-in (mock backend creates a demo Gmail account).
        page.get_by_role("button", name="添加账号").first.click()
        wizard = page.get_by_role("dialog", name="添加邮箱账号")
        wizard.wait_for(state="visible", timeout=5000)
        assert wizard.get_by_role("tab", name="快速登录").get_attribute("aria-selected") == "true"
        assert wizard.get_by_role("tab", name="授权码 / 应用密码").count() == 1
        wizard.get_by_role("button", name="浏览器登录 Google · Gmail").click()
        wizard.wait_for(state="hidden", timeout=8000)
        page.wait_for_timeout(500)
        assert page.get_by_text("lin.chen@gmail.com").count() >= 1, "OAuth account missing after quick sign-in"
        print("✓ browser OAuth quick sign-in flow works")

        browser.close()

    if errors:
        print("FAIL: browser reported errors:")
        for line in errors:
            print("  ", line)
        return 1
    print("E2E SMOKE OK")
    return 0


if __name__ == "__main__":
    sys.exit(main())
