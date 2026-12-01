import assert from 'node:assert/strict';
import { ArcticWorkerClient, ArcticEngineError } from '../src/index.mjs';

const client = new ArcticWorkerClient();

try {
  // 1. Version & format detection
  const ver = await client.version();
  assert.equal(ver, '0.1.0');
  assert.equal(await client.detectFormat('# %%\nprint(1)'), 'py');
  assert.equal(await client.detectFormat('{"nbformat":4,"cells":[]}'), 'ipynb');

  // 2. Full two-way conversion through the Worker Thread WASM engine
  const sampleIpynb = JSON.stringify({
    nbformat: 4,
    nbformat_minor: 5,
    metadata: {
      kernelspec: { display_name: 'Python 3', language: 'python', name: 'python3' },
    },
    cells: [
      {
        cell_type: 'markdown',
        id: 'md-1',
        metadata: { tags: ['intro'] },
        source: ['# Electron WASM Test\n', '\n', 'Running inside a Worker Thread!'],
      },
      {
        cell_type: 'code',
        id: 'code-1',
        execution_count: 5,
        metadata: { tags: ['parameters'] },
        outputs: [{ output_type: 'stream', name: 'stdout', text: ['42\n'] }],
        source: ['%matplotlib inline\n', 'q = """\n', '# %%\n', 'SELECT 1;\n', '"""\n', 'print(42)'],
      },
    ],
  });

  // 3. Inspection & validation APIs
  const validation = await client.validateIpynb(sampleIpynb);
  assert.equal(validation.valid, true);
  assert.equal(validation.diagnostics.length, 0);

  const badValidation = await client.validateIpynb('{broken json');
  assert.equal(badValidation.valid, false);
  assert.equal(badValidation.errorCode, 'INVALID_IPYNB_JSON');

  const summary = await client.inspectIpynb(sampleIpynb);
  assert.equal(summary.value.totalCells, 2);
  assert.equal(summary.value.hasMagics, true);
  assert.equal(summary.value.cellsWithOutputs, 1);

  const rt = await client.verifyRoundtrip(sampleIpynb);
  assert.equal(rt.value.ok, true);
  assert.equal(rt.value.checkedCells, 2);

  // 4. Convert .ipynb -> .py -> merge back into .ipynb
  const pyRes = await client.ipynbToPy(sampleIpynb);
  assert.ok(pyRes.value.includes('# %matplotlib inline'));

  const editedPy = pyRes.value.replace('print(42)', 'print(100)');
  const merged = await client.mergePyIntoIpynb(editedPy, sampleIpynb, {
    clearOutputsOnChange: false,
  });
  const parsedMerged = await client.parseIpynb(merged.value);
  assert.ok(parsedMerged.value.cells[1].source.includes('print(100)'));
  assert.equal(parsedMerged.value.cells[1].executionCount, 5);
  assert.equal(parsedMerged.value.cells[1].outputs.length, 1);

  // 5. Structured error handling over Worker boundary
  await assert.rejects(
    () => client.ipynbToPy('{not json'),
    (err) => err instanceof ArcticEngineError && err.code === 'INVALID_IPYNB_JSON'
  );

  await assert.rejects(
    () => client.pyToIpynb('# %%\nx = 1\n', { generateMissingIds: false }),
    (err) => err instanceof ArcticEngineError && err.code === 'INVALID_CELL_ID'
  );

  console.log('OK: All Electron Worker + WASM API tests passed!');
} finally {
  await client.terminate();
}

// 6. A worker that has ended answers no one, and says so at once
await assert.rejects(() => client.version(), (err) => err.code === 'WORKER_ENDED');
const ending = new ArcticWorkerClient();
const asked = assert.rejects(ending.call('version'), (err) => err.code === 'WORKER_ENDED');
await ending.terminate();
await asked;
console.log('OK: an ended worker rejects');
