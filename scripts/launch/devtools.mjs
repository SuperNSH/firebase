const [port, method, params = "{}"] = process.argv.slice(2);
const ANSWER_MS = 5000;

function fail(reason) {
  console.error(`${method}: ${reason}`);
  process.exit(1);
}

setTimeout(() => fail("the page did not answer"), ANSWER_MS);
const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
const page = targets.find(({ type }) => type === "page");
if (!page) fail("no page is open");
const socket = new WebSocket(page.webSocketDebuggerUrl);
socket.onerror = () => fail("no connection to the page");
socket.onopen = () => socket.send(JSON.stringify({ id: 1, method, params: JSON.parse(params) }));
socket.onmessage = ({ data }) => {
  const message = JSON.parse(data);
  if (message.id !== 1) return;
  if (message.error) fail(message.error.message);
  process.exit(0);
};
