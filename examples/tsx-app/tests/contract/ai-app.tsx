import { mount, signal, Text } from "nsh";
import { AIErrorCode, FirebaseAI, getGenerativeModel, getLiveGenerativeModel } from "nsh-firebase/ai";
import { demoOptions, FirebaseError, initializeApp, useNative, WIRE_CODES } from "nsh-firebase/core";

const line = signal("running");
mount(() => <Text testID="contract">{line()}</Text>);

const called: string[] = [];
useNative({
  available: () => true,
  capabilities: () => JSON.stringify({ protocol: 2, platform: "ios", sdkVersion: "0", products: ["ai"], features: [], configured: true }),
  call: (name) => {
    called.push(name);
    return Promise.resolve("{}");
  },
  listen: () => () => {},
});

const ai = FirebaseAI.googleAI({ app: initializeApp(demoOptions()) });
const params = { model: "gemini-x" };
const calls = [
  () => getGenerativeModel(ai, params).generateContent("hi"),
  () => getGenerativeModel(ai, params).generateContentStream("hi"),
  () => getGenerativeModel(ai, params).countTokens("hi"),
  () => getLiveGenerativeModel(ai, params).connect(),
];

async function run(): Promise<object> {
  const codes: string[] = [];
  for (const call of calls) {
    await call().catch((error: unknown) => codes.push(error instanceof FirebaseError ? error.code : String(error)));
  }
  return {
    codes,
    called: called.filter((name) => name.startsWith("firebase.ai")),
    wire: Object.values(WIRE_CODES.ai).sort(),
    public: Object.values(AIErrorCode).sort(),
  };
}

run().then(
  (value) => line.set(JSON.stringify(value)),
  (error) => line.set(JSON.stringify(`threw ${error}`)),
);
