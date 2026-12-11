# Cloud Storage status

Cloud Storage runs in the pure tier on every target: Rust in
`crates/nsh-firebase-storage`, TypeScript in `tsx/storage`, with the same
names, codes and behavior. It talks to the Firebase Storage REST service and
its resumable upload protocol. Nothing needs the native SDKs. One native call,
`firebase.storage.copyUri`, copies a `content://` or `ph://` file so that
`putFile` can read it.

## How transfers behave

- An upload opens a session, asks it how many bytes it holds, and sends the
  rest in slices. Slices start at 256 KiB and double up to 16 MiB. A failure or
  a resume goes back to 256 KiB.
- Status 408, 429 and 5xx, and lost connections, are retried after 1, 2, 4 …
  64 seconds until the retry time runs out, which ends the call with
  `storage/retry-limit-exceeded`. The limits start at 10 minutes for uploads
  and downloads and 2 minutes for other calls. An upload that moved forward
  starts its limit again.
- `pause` stops the request that is running. `resume` asks the session what
  arrived and goes on from there. `cancel` ends the task with
  `storage/canceled` and tells the server to drop the session. Each returns
  whether it did anything.
- A task belongs to no view, so it goes on when the view that started it is
  gone.
- `writeToFile` reads the object in ranges. An object that changes in between
  ends the download with `storage/unknown`. In Rust the bytes go to
  `<path>.part`, which takes the real name at the end.
- `md5Hash` in the upload metadata is compared with the hash of the stored
  object. A difference is `storage/invalid-checksum`.

## Limits

- NSH's `fs/promises` reads files of up to 64 MiB and writes up to 8 MiB, and
  cannot read or write part of a file. In TypeScript, `putFile` of a larger
  file and `writeToFile` of a larger object fail with
  `storage/invalid-argument`. Rust has no such limit.
- A page has no files in Rust, so there `put_file` and `write_to_file` fail
  with `core/unavailable`.
- In TypeScript the app has to grant `capabilities.fs` for the paths it uses.

## Parity with the modular API

| Name | Status | Note |
| --- | --- | --- |
| `SDK_VERSION` | done | the version of this package |
| `StringFormat` | done | |
| `TaskEvent`, `TaskState` | done | |
| `connectStorageEmulator` | done | Rust: `FirebaseStorage::connect_emulator` |
| `getStorage` | done | one instance per app and bucket. Rust: `FirebaseStorage::new`, `with_bucket` |
| `ref` | done | a path, a `gs://` URL or a download URL. Rust: `ref`, `ref_from_url` |
| `getMetadata`, `updateMetadata` | done | `null` clears a field. Rust: `SettableMetadata.cleared` |
| `getDownloadURL` | done | Rust: `download_url` |
| `deleteObject` | done | Rust: `delete` |
| `list`, `listAll` | done | Rust: `list_page`, `list_all` |
| `getBytes` | done | with a largest size |
| `getBlob` | done | TypeScript only, Rust has no Blob |
| `getStream` | done | Rust: `StorageStream` |
| `uploadBytes`, `uploadBytesResumable` | done | Rust: `upload` |
| `uploadString` | done | raw, base64, base64url and data URL. Rust: `put_string` |
| `putFile`, `writeToFile` | done | Rust: `put_file`, `write_to_file` |
| `setMaxUploadRetryTime`, `setMaxDownloadRetryTime`, `setMaxOperationRetryTime` | done | |

## Tests

| What | Rust | TypeScript |
| --- | --- | --- |
| Codes, retries, tasks, lists, metadata | `tests/storage_cases.rs`, `tests/storage_ui.rs` | `tests/storage-cases.test.tsx`, `tests/storage.test.tsx` |
| Files | `tests/storage_cases.rs` | `tests/storage-files/` |
| URLs, paths, string formats, statuses, list pages | `src/vectors.rs` | `tests/storage-cases.test.tsx` |
| `copyUri` contract | `tests/wire.rs` | `tests/contract/storage.test.tsx` |
| Emulator | `tests/emulator_storage.rs` | `tests/emulator/storage*.sandbox.test.tsx` |

The two languages read the same vectors, in
`contract/engine-vectors/storage/vectors.json`.

Not verified: a real Storage bucket, since every test runs against stubs or
the emulator, and `copyUri` on a device, which needs the native module.
