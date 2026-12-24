import { beforeEach, describe, expect, it } from "vitest";
import { api } from "../lib/api";
import * as mock from "../lib/mock";
import { FEATURE_KEYS, toFrontendKey, toRustKey, useFeatures, type FeatureKey } from "./features";

describe("feature switches", () => {
  beforeEach(() => {
    mock.resetMockDb();
    useFeatures.setState({ flags: Object.fromEntries(FEATURE_KEYS.map((k) => [k, true])) as Record<FeatureKey, boolean>, loaded: false });
  });

  it("maps camelCase frontend keys to snake_case IPC keys", () => {
    expect(FEATURE_KEYS.map(toRustKey)).toContain("scheduled_send");
    expect(toFrontendKey("scheduled_send")).toBe("scheduledSend");
    expect(toFrontendKey(toRustKey("undoSend"))).toBe("undoSend");
  });

  it("loads, toggles and persists switches", async () => {
    await useFeatures.getState().load();
    expect(useFeatures.getState().loaded).toBe(true);
    expect(useFeatures.getState().enabled("threading")).toBe(true);

    await useFeatures.getState().set("threading", false);
    expect(useFeatures.getState().enabled("threading")).toBe(false);
    const raw = await api.getFeatures();
    expect(raw.threading).toBe(false);
    expect(raw.rules).toBe(true);
  });
});

describe("rules and block/allow lists (mock)", () => {
  beforeEach(() => {
    mock.resetMockDb();
  });

  it("stores rules, toggles them and deletes them", async () => {
    const rule = await mock.addRule({
      accountId: 1,
      name: "归档季度",
      enabled: true,
      condition: { subjectContains: "季度" },
      action: { markRead: true },
    });
    expect(rule.id).toBeGreaterThan(0);
    expect(await mock.listRules()).toHaveLength(1);
    expect(await mock.setRuleEnabled(rule.id, false)).toBe(true);
    expect((await mock.listRules())[0].enabled).toBe(false);
    expect(await mock.deleteRule(rule.id)).toBe(true);
    expect(await mock.listRules()).toHaveLength(0);
  });

  it("round-trips block and allow lists", async () => {
    await mock.setPatternList("blocklist", [" spam.example ", "noreply"]);
    await mock.setPatternList("allowlist", ["vip@spam.example"]);
    expect(await mock.getPatternList("blocklist")).toEqual(["spam.example", "noreply"]);
    expect(await mock.getPatternList("allowlist")).toEqual(["vip@spam.example"]);
  });
});
