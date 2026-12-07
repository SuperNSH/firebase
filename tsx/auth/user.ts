export interface AuthUser {
  uid: string;
  email: string | null;
  isAnonymous: boolean;
  idToken: string;
  refreshToken: string;
  expiresAtMs: number;
  nextRefreshAtMs: number;
}

export type Credential =
  | { kind: "password"; email: string; password: string }
  | { kind: "custom-token"; token: string }
  | { kind: "id-token"; idToken: string };
