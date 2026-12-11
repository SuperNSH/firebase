# Firebase AI Logic status

Area: crates/nsh-firebase-ai, tsx/ai and tsx/vertexai. Both languages call
the Firebase AI Logic service over HTTP and WebSockets; no call goes to a
native SDK, so every platform runs the same code. The tests are
crates/nsh-firebase-ai/tests/ai and examples/tsx-app/tests/ai, and both read
the vectors in contract/engine-vectors/ai. They run against scripted
servers. Nothing here has run against the real service.

## What differs from the reference libraries

- Transport failures keep the core codes: `core/network`, `core/timeout`,
  `core/cancelled`, `core/access-denied`. An HTTP error status is
  `ai/fetch-error` or `ai/api-not-enabled`, and `customErrorData.kind`
  says which of FlutterFire's typed exceptions it would be.
- `getAI` takes no `appCheck` or `auth`: the tokens come from the app's
  own token providers, which the Auth and App Check products set.
- A TSX app lists `firebasevertexai.googleapis.com` among the network hosts
  in its nsh.json. Without it, every call fails with `core/access-denied`.
- The default location of `AgentPlatformBackend` is `global`;
  `getVertexAI` keeps `us-central1`.
- A chat answers function calls in both modes. A single `generateContent`
  answers them too; `generateContentStream` hands them to the app. A limit
  of 10 rounds applies (`maxSequentialFunctionCalls`).
- A failed chat message leaves the history as it was, and the next message
  goes out. React Native Firebase stops the chat there.
- The Gemini Developer API's `promptFeedback` and the usage report of a
  stream are kept. React Native Firebase drops both.
- The on-device modes of `InferenceMode` exist as names only; no NSH
  platform has an on-device model to run.
- A browser cannot set headers on a WebSocket, so a Live session on the web
  goes without App Check and Auth tokens.
- A Live session carries audio as base64 PCM. Recording and playing it is
  the app's part.

## Codes

`ai/error`, `ai/request-error`, `ai/response-error`, `ai/fetch-error`,
`ai/session-closed`, `ai/invalid-content`, `ai/api-not-enabled`,
`ai/invalid-schema`, `ai/no-api-key`, `ai/no-app-id`, `ai/no-model`,
`ai/no-project-id`, `ai/parse-failed`, `ai/unsupported`.

## Parity with React Native Firebase

| Name | Decision | Note |
| --- | --- | --- |
| `getAI`, `getGenerativeModel`, `getLiveGenerativeModel`, `getTemplateGenerativeModel` | done | Rust: the same names in snake case |
| `Backend`, `BackendType`, `GoogleAIBackend`, `AgentPlatformBackend` | done | Rust: the enum `Backend` |
| `AIModel`, `GenerativeModel`, `TemplateGenerativeModel`, `LiveGenerativeModel` | done | Rust has no base class |
| `ChatSession`, `ChatSessionBase`, `TemplateChatSession`, `LiveSession` | done | Rust has no base class |
| `AIError`, `AIErrorCode` | done | the codes are the contract's, with the prefix `ai/` |
| `Schema`, `AnyOfSchema`, `ArraySchema`, `BooleanSchema`, `IntegerSchema`, `NumberSchema`, `ObjectSchema`, `StringSchema`, `SchemaType` | done | Rust: the builders of `Schema` |
| `BlockReason`, `FinishReason`, `HarmBlockMethod`, `HarmBlockThreshold`, `HarmCategory`, `HarmProbability`, `HarmSeverity` | done | |
| `FunctionCallingMode`, `Modality`, `ResponseModality`, `ThinkingLevel`, `Language`, `Outcome`, `URLRetrievalStatus`, `ImageConfigAspectRatio`, `ImageConfigImageSize`, `LiveResponseType`, `POSSIBLE_ROLES` | done | Rust: `Role` and `LiveServerMessage` for the last two |
| `InferenceMode` | done | names only, see above |
| `getVertexAI`, `VERTEX_TYPE`, `VertexAIModel`, `VertexAIError`, `VertexAIErrorCode` | done | aliases over the Agent Platform |

Imagen is out of scope: both reference libraries took it out of their
public exports.
