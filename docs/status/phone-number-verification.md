# Phone Number Verification status

Phone Number Verification is `tsx/phone-number-verification` and `crates/nsh-firebase-phone-number-verification`. Google ships it for Android only. Everywhere else, and without a native module that lists `phoneNumberVerification`, every call fails with `core/unavailable`.

`isSupported()` tells what is known now. In an embedding host it is false until the first native call has asked the host. Whether the SIM works is a question for `getVerificationSupportInfo`.

## Parity with React Native Firebase

| Name | State | Note |
|---|---|---|
| `getVerificationSupportInfo` | done | `support_info` in Rust. |
| `getVerifiedPhoneNumber` | done | `verified_number` in Rust. No time limit: the system's consent sheet ends it. |
| `enableTestSession` | done | |
| `getDigitalCredentialPayload` | done | `digital_credential_payload` in Rust. |
| `exchangeCredentialResponseForPhoneNumber` | done | `exchange_credential` in Rust. |
| `PnvErrorCode` | done | `pnv_error_code` in Rust. |

Times are milliseconds since 1970, where React Native Firebase has seconds. FlutterFire has no Phone Number Verification.

## Limits

The tests use a fake native module. No number has been verified.
