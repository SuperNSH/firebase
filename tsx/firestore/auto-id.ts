const CHARS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

export function autoId(): string {
  return Array.from({ length: 20 }, () => CHARS[Math.floor(Math.random() * CHARS.length)]).join("");
}
