import { contractSuite } from "./runner";

contractSuite("crashlytics", "./crashlytics-app.tsx", { platform: "ios" });
