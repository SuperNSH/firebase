const REPLACEMENTS: [RegExp, string][] = [
  [/(\b[a-z][a-z0-9+.-]*:\/\/)[^\s/?#@`"']*@/gi, "$1"],
  [/(\b[a-z][a-z0-9+.-]*:\/\/[^\s?#`"']*)[?#][^\s`"']*/gi, "$1?[redacted]"],
  [/\bBearer\s+[^\s`"']+/gi, "Bearer [redacted]"],
  [/\beyJ[\w-]+\.[\w-]+\.[\w-]*/g, "[redacted]"],
  [/\bAIza[\w-]{10,}/g, "[redacted]"],
];

export function redact(text: string): string {
  return REPLACEMENTS.reduce((result, [pattern, replacement]) => result.replace(pattern, replacement), text);
}
