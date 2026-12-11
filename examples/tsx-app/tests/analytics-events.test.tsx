import { describe, expect, open, test } from "nsh/test";
import expected from "./analytics-events.json";

const INVALID = "core/invalid-argument";

describe("the standard analytics events", () => {
  test("every helper logs its event, and bad parameters are refused", async () => {
    const app = await open("./analytics-events-app.tsx", { clock: {}, platform: "android" });
    await app.waitUntil(() => !app.texts().includes("running"));
    const result = JSON.parse(app.texts().join(""));
    expect(result.events).toEqual([
      ...Object.values(expected),
      { event: "app_open", params: {} },
      { event: "tutorial_begin", params: {} },
      { event: "tutorial_complete", params: {} },
      { event: "view_cart", params: { promo: "spring" } },
      { event: "custom", params: { items: [{ item_id: "sku-1" }] } },
    ]);
    expect(result.refused).toEqual([INVALID, INVALID, INVALID, "accepted", INVALID, INVALID, INVALID, INVALID]);
    expect(result.purchase).toBe("core/unavailable");
  });
});
