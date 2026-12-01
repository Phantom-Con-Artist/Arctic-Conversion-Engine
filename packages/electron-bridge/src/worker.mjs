import { parentPort } from 'node:worker_threads';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
// Loads the wasm-bindgen nodejs target generated into `packages/electron-bridge/wasm/`
const wasm = require('../wasm/arctic_wasm.js');

if (!parentPort) {
  throw new Error('arctic-worker must be launched as a Node worker_threads Worker');
}

parentPort.on('message', (msg) => {
  const { id, method, args } = msg;
  try {
    const fn = wasm[method];
    if (typeof fn !== 'function') {
      throw new Error(`[UNKNOWN_METHOD] Method '${method}' does not exist on arctic-wasm`);
    }
    const result = fn(...args);
    parentPort.postMessage({ id, ok: true, result });
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    const match = /^\[([A-Z0-9_]+)\]\s*(.*)$/.exec(message);
    parentPort.postMessage({
      id,
      ok: false,
      error: {
        code: match ? match[1] : 'ARCTIC_ENGINE_ERROR',
        message: match ? match[2] : message,
      },
    });
  }
});
