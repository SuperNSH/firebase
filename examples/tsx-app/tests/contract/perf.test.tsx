import { contractSuite } from "./runner";

contractSuite("perf", "./perf-app.tsx", { platform: "ios" });
