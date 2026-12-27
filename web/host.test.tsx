import { expect, open, test } from "nsh/test";

test("the page host answers the contract without a browser and rejects unknown names at once", async () => {
  const app = await open("./HostProbe.tsx");
  await app.waitFor("text:done");
  const shown = app.texts();
  expect(shown).toContain(
    'capabilities ok {"protocol":2,"platform":"web","sdkVersion":"13.5.0","products":[],"features":[],"configured":false}',
  );
  expect(shown).toContain("unknown core/host-error at once");
  expect(shown).toContain('configure ok {"configured":true}');
  expect(shown).toContain("analytics core/unavailable");
  for (const name of ["appInstanceId", "sessionId", "resetData", "sessionTimeout", "clientId"]) {
    expect(shown).toContain(`${name} core/unavailable`);
  }
  for (const name of ["autoInit", "deliveryMetrics", "presentation"]) {
    expect(shown).toContain(`${name} core/unavailable`);
  }
  expect(shown).toContain("popup core/unavailable");
});
