import { beforeEach, describe, expect, it } from "vitest";
import { renderToStaticMarkup } from "react-dom/server";
import { createTranslator } from "../i18n";
import { api } from "../lib/api";
import * as mock from "../lib/mock";
import { CommandPalette } from "../components/CommandPalette";
import { useFeatures } from "./features";
import { DEFAULT_SHORTCUTS, useShortcuts } from "./shortcuts";

describe("saved searches and shortcuts", () => {
  beforeEach(() => {
    mock.resetMockDb();
    useFeatures.setState((state) => ({ flags: { ...state.flags, customShortcuts: true } }));
    useShortcuts.setState({ shortcuts: { ...DEFAULT_SHORTCUTS } });
  });

  it("stores saved searches in the mock backend", async () => {
    const created = await api.addSavedSearch("未读带附件", "is:unread has:attachments");
    expect(created.query).toBe("is:unread has:attachments");
    expect(await api.listSavedSearches()).toHaveLength(1);
    expect(await api.deleteSavedSearch(created.id)).toBe(true);
    expect(await api.listSavedSearches()).toHaveLength(0);
  });

  it("rebinds shortcuts and respects the customShortcuts feature switch", async () => {
    await useShortcuts.getState().load();
    expect(useShortcuts.getState().actionForKey("j")).toBe("next");
    await useShortcuts.getState().rebind("next", "n");
    expect(useShortcuts.getState().actionForKey("n")).toBe("next");
    expect(useShortcuts.getState().actionForKey("j")).toBeNull();
    expect((await api.getShortcuts()).next).toBe("n");

    useFeatures.setState((state) => ({
      flags: { ...state.flags, customShortcuts: false },
    }));
    expect(useShortcuts.getState().actionForKey("j")).toBe("next");
    expect(useShortcuts.getState().actionForKey("n")).toBeNull();
    await useShortcuts.getState().reset();
    expect(useShortcuts.getState().shortcuts).toEqual(DEFAULT_SHORTCUTS);
  });

  it("renders command palette with folders and saved searches", () => {
    const html = renderToStaticMarkup(
      <CommandPalette
        open
        t={createTranslator("zh-CN")}
        folders={[{ id: 1, accountId: 1, name: "INBOX", rawName: "INBOX", delimiter: "/", role: "inbox", selectable: true, uidValidity: null, lastSyncedUid: 0 }]}
        savedSearches={[{ id: 1, name: "未读", query: "is:unread", createdAt: 1 }]}
        onClose={() => {}}
        onCompose={() => {}}
        onRefresh={() => {}}
        onSettings={() => {}}
        onSelectFolder={() => {}}
        onRunSearch={() => {}}
      />,
    );
    expect(html).toContain("指令中心");
    expect(html).toContain("INBOX");
    expect(html).toContain("未读");
  });
});
