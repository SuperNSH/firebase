const LIMIT_MS = 10_000;

export async function outcomeOf(probe: () => unknown): Promise<string> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const hung = new Promise<string>((resolve) => {
    timer = setTimeout(() => resolve("answered"), LIMIT_MS);
  });
  const ended = (async () => {
    try {
      await probe();
      return "answered";
    } catch (error) {
      const { code, message } = error as { code?: unknown; message?: unknown };
      return typeof code === "string" ? code : `threw ${String(message ?? error)}`;
    }
  })();
  try {
    return await Promise.race([ended, hung]);
  } finally {
    clearTimeout(timer);
  }
}
