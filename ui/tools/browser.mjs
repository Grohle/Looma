// Driving the Chrome that is installed, over its own protocol and nothing else.

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** A connection to the page over Chrome's own protocol. */
export async function connect(port) {
  const pages = await (await fetch(`http://127.0.0.1:${port}/json`)).json();
  const socket = new WebSocket(pages.find((p) => p.type === 'page').webSocketDebuggerUrl);
  await new Promise((r) => socket.addEventListener('open', r));
  const waiting = new Map();
  const listeners = new Map();
  let id = 0;
  socket.addEventListener('message', ({ data }) => {
    const msg = JSON.parse(data);
    if (msg.id) {
      const { done, fail } = waiting.get(msg.id);
      waiting.delete(msg.id);
      if (msg.error) fail(new Error(msg.error.message));
      else done(msg.result);
    } else listeners.get(msg.method)?.(msg.params);
  });
  const send = (method, params = {}) =>
    new Promise((done, fail) => {
      id += 1;
      waiting.set(id, { done, fail });
      socket.send(JSON.stringify({ id, method, params }));
    });
  const run = async (expression) => {
    const r = await send('Runtime.evaluate', { expression: `(async () => { ${expression} })()`, awaitPromise: true, returnByValue: true, userGesture: true });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
  const until = async (what, expression, ms = 30_000) => {
    for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) {
      const value = await run(expression).catch(() => null);
      if (value) return value;
    }
    throw new Error(`never happened: ${what}\n${await run("return [...document.querySelectorAll('.window, .toast')].map((e) => e.innerText).join('\\n')").catch(String)}`);
  };
  return { send, run, until, on: (method, fn) => listeners.set(method, fn) };
}
