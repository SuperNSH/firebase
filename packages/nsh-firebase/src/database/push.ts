const PUSH_CHARS = "-0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz";
const RAND_CHARS = 12;

let lastMs = 0;
let lastRand: number[] = [];

export function pushId(nowMs: number = Date.now()): string {
  const duplicate = nowMs === lastMs;
  lastMs = nowMs;
  let now = nowMs;
  const chars: string[] = [];
  for (let i = 0; i < 8; i++) {
    chars.unshift(PUSH_CHARS[now % 64]);
    now = Math.floor(now / 64);
  }
  if (now !== 0) throw new Error("cannot push at a time past the 8 timestamp characters");
  if (duplicate) {
    let i = RAND_CHARS - 1;
    for (; i > 0 && lastRand[i] === 63; i--) lastRand[i] = 0;
    lastRand[i] = (lastRand[i] + 1) % 64;
  } else {
    lastRand = Array.from({ length: RAND_CHARS }, () => Math.floor(Math.random() * 64));
  }
  return chars.join("") + lastRand.map((index) => PUSH_CHARS[index]).join("");
}
