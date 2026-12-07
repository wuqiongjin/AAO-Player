import type { PackCategory } from './types';

export type PackDiagnosticCode =
  | 'source-not-found'
  | 'source-unavailable'
  | 'pack-missing'
  | 'pack-invalid'
  | 'invalid-path'
  | 'file-missing'
  | 'placeholder';

export interface PackDiagnostic {
  level: 'warn' | 'error';
  code: PackDiagnosticCode;
  category: PackCategory;
  message: string;
  sourceId?: string;
  packId?: string;
  relativePath?: string;
}
