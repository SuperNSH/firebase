const functions = require("firebase-functions/v1");
const { HttpsError, onCall } = require("firebase-functions/v2/https");

exports.ping = functions.https.onCall((data) => ({ pong: true, sent: data ?? null }));

exports.add = functions.https.onCall((data) => {
  const a = Number(data && data.a);
  const b = Number(data && data.b);
  if (Number.isNaN(a) || Number.isNaN(b)) {
    throw new functions.https.HttpsError("invalid-argument", "a and b must be numbers");
  }
  return { sum: a + b };
});

exports.fail = functions.https.onCall(() => {
  throw new functions.https.HttpsError("failed-precondition", "not ready", { quota: 9 });
});

exports.slow = functions.https.onCall(() => new Promise((resolve) => setTimeout(resolve, 10_000)));

exports.count = onCall(async (request, response) => {
  const to = Number(request.data && request.data.to);
  if (!(to >= 0)) throw new HttpsError("out-of-range", "count to what?", { to });
  for (let n = 1; n <= to; n += 1) await response.sendChunk({ n });
  return { total: to };
});

exports.sum = onCall((request) => ({ sum: request.data.a + request.data.b }));
