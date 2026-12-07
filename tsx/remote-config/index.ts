export {
  getRemoteConfig,
  RemoteConfig,
  NativeRemoteConfig,
  NATIVE_SET_DEFAULTS,
  NATIVE_GET_DEFAULTS,
  NATIVE_FETCH_AND_ACTIVATE,
  NATIVE_GET,
  OAUTH_MESSAGE,
} from "./client";
export type { RemoteConfigClient } from "./types";
export { RC_CODES } from "./codes";
export { parseRemoteConfigTemplate } from "./template";
export type {
  FetchAndActivateResult,
  ParsedCondition,
  ParsedParameter,
  ParsedRemoteConfigTemplate,
  RemoteConfigConfig,
  RemoteConfigDefaults,
  RemoteConfigStatus,
  RemoteConfigTransport,
} from "./types";
