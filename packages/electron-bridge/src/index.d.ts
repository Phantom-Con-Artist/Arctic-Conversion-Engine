import type {
  ConvertOptions,
  EngineResult,
  InputFormat,
  NotebookIR,
  NotebookSummary,
  RoundtripReport,
  ValidationResult,
} from './types.js';

export * from './types.js';

export declare class ArcticEngineError extends Error {
  readonly code: string;
  constructor(code: string, message: string);
}

export declare class ArcticWorkerClient {
  version(): Promise<string>;
  detectFormat(input: string): Promise<InputFormat>;
  validateIpynb(ipynbJson: string, options?: ConvertOptions): Promise<ValidationResult>;
  inspectIpynb(ipynbJson: string, options?: ConvertOptions): Promise<EngineResult<NotebookSummary>>;
  inspectPy(pySource: string, options?: ConvertOptions): Promise<EngineResult<NotebookSummary>>;
  verifyRoundtrip(ipynbJson: string, options?: ConvertOptions): Promise<EngineResult<RoundtripReport>>;
  parseIpynb(ipynbJson: string, options?: ConvertOptions): Promise<EngineResult<NotebookIR>>;
  parsePy(pySource: string, options?: ConvertOptions): Promise<EngineResult<NotebookIR>>;
  emitPy(notebook: NotebookIR, options?: ConvertOptions): Promise<EngineResult<string>>;
  emitIpynb(notebook: NotebookIR, options?: ConvertOptions): Promise<EngineResult<string>>;
  ipynbToPy(ipynbJson: string, options?: ConvertOptions): Promise<EngineResult<string>>;
  pyToIpynb(pySource: string, options?: ConvertOptions): Promise<EngineResult<string>>;
  mergePyIntoIpynb(
    pySource: string,
    existingIpynbJson: string,
    options?: ConvertOptions
  ): Promise<EngineResult<string>>;
  terminate(): Promise<void>;
}
