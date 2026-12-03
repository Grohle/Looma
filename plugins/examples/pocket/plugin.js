// An example garment plugin (docs/PLUGINS.md). It runs in a worker and speaks only by messages.

// ---- the messages, as a pair of functions: copy this part into your own plugin ---------------
let run = null;
let calls = 0;
const waiting = new Map();

function ask(message) {
  return new Promise((resolve, reject) => {
    calls += 1;
    waiting.set(calls, { resolve, reject });
    postMessage({ ...message, id: run.id, call: calls });
  });
}
/** Runs a command of the engine and gives its result; throws when the engine refuses it. */
const execute = (command, args = {}) => ask({ type: 'execute', command, args });
/** The garment as it is now: patterns, seams, fabrics, mannequin. */
const garment = () => ask({ type: 'garment' });

addEventListener('message', async ({ data }) => {
  if (data.type === 'init') postMessage({ type: 'ready', abi: 1 });
  if (data.type === 'result') {
    const { resolve, reject } = waiting.get(data.call);
    waiting.delete(data.call);
    if (data.ok) resolve(data.result);
    else reject(new Error(data.error.message));
  }
  if (data.type === 'run') {
    run = data;
    try {
      const message = await actions[data.action](data.args, data.lang);
      postMessage({ type: 'done', id: data.id, message });
    } catch (error) {
      postMessage({ type: 'error', id: data.id, message: error.message });
    }
  }
});

// ---- the plugin itself ------------------------------------------------------------------------
const actions = {
  async add({ width, height, pattern }, lang) {
    if (width < 40 || height < 40) throw new Error(lang === 'es' ? 'un bolsillo mide al menos 40 mm de lado' : 'a pocket is at least 40 mm each way');
    const name = lang === 'es' ? 'Bolsillo' : 'Pocket';
    const made = await execute('pattern.add-rectangle', { width, height, name });
    if (pattern !== undefined) {
      const piece = (await garment()).patterns.find((p) => p.id === pattern);
      if (!piece) throw new Error(lang === 'es' ? 'esa pieza no existe' : 'there is no such piece');
      await execute('pattern.set-fabric', { pattern: made.pattern, fabric: piece.fabric });
      const { origin, yaw } = piece.placement;
      const turn = (yaw * Math.PI) / 180;
      await execute('pattern.place', { pattern: made.pattern, x: origin[0] + Math.sin(turn) * 30, y: origin[1], z: origin[2] + Math.cos(turn) * 30, yaw });
    }
    return { en: `added a pocket of ${width} × ${height} mm`, es: `añadido un bolsillo de ${width} × ${height} mm` };
  },
};
