import { Worker } from 'node:worker_threads';
import { fileURLToPath } from 'node:url';
import path from 'node:path';

export class ArcticEngineError extends Error {
  constructor(code, message) {
    super(message);
    this.name = 'ArcticEngineError';
    this.code = code;
  }
}

/**
 * Host-agnostic async client that runs `arctic-wasm` inside a dedicated Node Worker Thread.
 * Drop directly into Electron's Main process (and expose via `ipcMain.handle`) so heavy
 * multi-megabyte notebook conversions never block the UI or Main event loop.
 */
export class ArcticWorkerClient {
  constructor() {
    const dir = path.dirname(fileURLToPath(import.meta.url));
    this.worker = new Worker(path.join(dir, 'worker.mjs'));
    this.nextId = 1;
    this.pending = new Map();

    this.worker.on('message', (msg) => {
      const entry = this.pending.get(msg.id);
      if (!entry) return;
      this.pending.delete(msg.id);
      if (msg.ok) {
        entry.resolve(msg.result);
      } else {
        entry.reject(new ArcticEngineError(msg.error.code, msg.error.message));
      }
    });

    this.ended = null;
    const end = (err) => {
      this.ended ??= err;
      for (const entry of this.pending.values()) {
        entry.reject(this.ended);
      }
      this.pending.clear();
    };
    this.worker.on('error', (err) => end(new ArcticEngineError('WORKER_FAILED', err?.message ?? String(err))));
    this.worker.on('exit', () => end(new ArcticEngineError('WORKER_ENDED', 'The conversion worker has ended.')));
  }

  call(method, ...args) {
    // Nobody answers once the worker is gone, so nobody may wait
    if (this.ended) return Promise.reject(this.ended);
    return new Promise((resolve, reject) => {
      const id = this.nextId++;
      this.pending.set(id, { resolve, reject });
      try {
        this.worker.postMessage({ id, method, args });
      } catch (err) {
        this.pending.delete(id);
        reject(err);
      }
    });
  }

  version() { return this.call('version'); }
  detectFormat(input) { return this.call('detectFormat', input); }
  validateIpynb(ipynbJson, options) { return this.call('validateIpynb', ipynbJson, options); }
  inspectIpynb(ipynbJson, options) { return this.call('inspectIpynb', ipynbJson, options); }
  inspectPy(pySource, options) { return this.call('inspectPy', pySource, options); }
  verifyRoundtrip(ipynbJson, options) { return this.call('verifyRoundtrip', ipynbJson, options); }
  parseIpynb(ipynbJson, options) { return this.call('parseIpynb', ipynbJson, options); }
  parsePy(pySource, options) { return this.call('parsePy', pySource, options); }
  emitPy(notebook, options) { return this.call('emitPy', notebook, options); }
  emitIpynb(notebook, options) { return this.call('emitIpynb', notebook, options); }
  ipynbToPy(ipynbJson, options) { return this.call('ipynbToPy', ipynbJson, options); }
  pyToIpynb(pySource, options) { return this.call('pyToIpynb', pySource, options); }
  mergePyIntoIpynb(pySource, existingIpynbJson, options) {
    return this.call('mergePyIntoIpynb', pySource, existingIpynbJson, options);
  }

  async terminate() {
    await this.worker.terminate();
  }
}
