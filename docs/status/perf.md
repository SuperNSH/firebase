# Performance status

Performance and the network monitor. The TSX clients are `tsx/perf` and
`tsx/monitor`. The Rust client is `crates/nsh-firebase-perf`.

## Performance

Traces and HTTP metrics go to the Firebase SDK where it is linked: the native
module with its `perf` feature on iOS and Android, or the page host on the web. Elsewhere
they stay in the client's last 500 records and go to its `transport`, if it has
one: Firebase Performance has no public API to send them to. A failure of the
SDK itself reaches the caller. Screen traces and the collection and
instrumentation toggles exist only in the SDK, so they reject
`core/unavailable` without it.

`measureFetch` (TSX) and `measured_send` (Rust) time each request as an HTTP
metric, up to the response headers in TSX and to the end of the body in Rust.
They do nothing on iOS, where the SDK already measures NSH's requests.

## Parity with React Native Firebase

| API | Decision | Note |
| --- | --- | --- |
| `getPerformance`, `initializePerformance`, `SDK_VERSION` | done | |
| `trace` | done | Metrics cross to the SDK as integers. |
| `httpMetric` | done | With a monitor event it makes a record. |
| `newScreenTrace`, `startScreenTrace` | done | Needs the Firebase SDK. |

## The network monitor

`Monitor` keeps the last 500 requests and gives counts, error rates and
percentiles by host and path. `instrumentFetch` (TSX) and `instrumented_send`
(Rust) record requests in it. `bun tools/collector/server.ts` runs a local
collector on `127.0.0.1:18742`.

URLs lose their credentials, query and fragment before they are recorded or
sent.

A TSX event's `durationMs` ends at the response headers, because the monitor
does not read the caller's body. A Rust event's ends with the body, and its
`ttfbMs` is null.

## Tests

- `examples/tsx-app/tests/contract/perf.test.tsx` and
  `crates/nsh-firebase-perf/tests/wire.rs` check every call against its vector.
- `examples/tsx-app/tests/perf.test.tsx`, `monitor.test.tsx` and
  `crates/nsh-firebase-perf/tests/perf_ui.rs` check timing, limits, redaction
  and the fallback.

Not verified: a trace in a real Firebase console, which needs a real project.
Automatic HTTP traces on Android need Google's Gradle bytecode plugin, which
NSH does not run; explicit traces and metrics are the only ones sent there.
macOS, Linux and Windows have no Performance SDK.
