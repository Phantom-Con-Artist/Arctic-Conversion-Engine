export type CellType = 'code' | 'markdown' | 'raw';
export type Severity = 'info' | 'warning' | 'error';
export type InputFormat = 'ipynb' | 'py';
export type MagicPolicy = 'comment' | 'preserve' | 'strip' | 'ipython';
export type MetadataPolicy = 'all' | 'minimal' | 'none';
export type LineEndingPolicy = 'lf' | 'crlf' | 'auto';

export interface ConvertOptions {
  magicPolicy?: MagicPolicy;
  metadataPolicy?: MetadataPolicy;
  lineEndings?: LineEndingPolicy;
  generateMissingIds?: boolean;
  clearOutputsOnChange?: boolean;
  /** Cell metadata keys the host owns: a merge keeps them from the existing notebook. */
  preserveMetadataKeys?: string[];
  /** Write pasted images into the cell headers, so the `.py` alone can give them back. */
  embedAttachments?: boolean;
}

export interface Diagnostic {
  severity: Severity;
  code: string;
  message: string;
  line?: number;
  cellIndex?: number;
}

export interface EngineResult<T> {
  value: T;
  diagnostics: Diagnostic[];
}

export interface CellIR {
  id: string;
  cellType: CellType;
  source: string;
  metadata: Record<string, unknown>;
  executionCount?: number | null;
  outputs?: unknown[];
  attachments?: Record<string, Record<string, string>>;
}

export interface NotebookIR {
  nbformat: number;
  nbformatMinor: number;
  metadata: Record<string, unknown>;
  cells: CellIR[];
}

export interface CellSummary {
  index: number;
  id: string;
  cellType: CellType;
  lineCount: number;
  charCount: number;
  hasOutputs: boolean;
  hasAttachments: boolean;
  tags: string[];
}

export interface NotebookSummary {
  nbformat: number;
  nbformatMinor: number;
  totalCells: number;
  codeCells: number;
  markdownCells: number;
  rawCells: number;
  cellsWithOutputs: number;
  cellsWithAttachments: number;
  hasMagics: boolean;
  kernelspecName?: string;
  language?: string;
  cells: CellSummary[];
}

export interface ValidationResult {
  valid: boolean;
  errorCode?: string;
  errorMessage?: string;
  diagnostics: Diagnostic[];
}

export interface RoundtripReport {
  ok: boolean;
  checkedCells: number;
  driftedCells: number[];
}

export interface ArcticEngineAPI {
  version(): string;
  detectFormat(input: string): InputFormat;
  validateIpynb(ipynbJson: string, options?: ConvertOptions): ValidationResult;
  inspectIpynb(ipynbJson: string, options?: ConvertOptions): EngineResult<NotebookSummary>;
  inspectPy(pySource: string, options?: ConvertOptions): EngineResult<NotebookSummary>;
  verifyRoundtrip(ipynbJson: string, options?: ConvertOptions): EngineResult<RoundtripReport>;
  parseIpynb(ipynbJson: string, options?: ConvertOptions): EngineResult<NotebookIR>;
  parsePy(pySource: string, options?: ConvertOptions): EngineResult<NotebookIR>;
  emitPy(notebook: NotebookIR, options?: ConvertOptions): EngineResult<string>;
  emitIpynb(notebook: NotebookIR, options?: ConvertOptions): EngineResult<string>;
  ipynbToPy(ipynbJson: string, options?: ConvertOptions): EngineResult<string>;
  pyToIpynb(pySource: string, options?: ConvertOptions): EngineResult<string>;
  mergePyIntoIpynb(
    pySource: string,
    existingIpynbJson: string,
    options?: ConvertOptions
  ): EngineResult<string>;
}
