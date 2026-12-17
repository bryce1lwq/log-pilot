export type AppTheme = "dark" | "light";

export type SettingsTab = "general" | "projects" | "ai" | "about";

export interface ProjectProfile {
  id: string;
  name: string;
  projectPath: string;
  ddlPath: string;
  packagePrefix: string;
}

export interface AppConfig {
  projectPath: string;
  ddlPath: string;
  packagePrefix: string;
  apiBaseUrl: string;
  apiKey: string;
  modelName: string;
  maxClusters: number;
  theme: AppTheme;
  customPrompt: string;
  projects: ProjectProfile[];
  activeProjectId: string;
  autoCheckUpdate?: boolean;
}

export interface StackFrame {
  className: string;
  methodName: string;
  fileName: string;
  lineNumber: number | null;
  rawLine: string;
  isBusiness: boolean;
}

export interface FileClusterSource {
  fileId: string;
  filePath: string | null;
  fileName: string;
  colorIndex: number;
  count: number;
  occurrenceLines: number[];
}

export type ClusterKind = "stack_exception" | "soft_biz_error" | "app_error";

export interface ErrorCluster {
  id: string;
  fingerprint: string;
  exceptionType: string;
  message: string;
  count: number;
  firstSeen: string;
  lastSeen: string;
  sampleTraceId: string | null;
  businessFrame: StackFrame | null;
  frames: StackFrame[];
  rawSample: string;
  occurrenceLines?: number[];
  fileSources?: FileClusterSource[];
  clusterKind?: ClusterKind | string;
  logLevel?: string;
  bizCode?: string | null;
  bizMsg?: string | null;
  sourceLocation?: string | null;
}

export interface LogSourceEntry {
  id: string;
  kind: "file" | "paste";
  filePath: string | null;
  rawText: string | null;
  fileName: string;
  colorIndex: number;
  scanResult: LogScanResult;
  groupId?: string | null;
  groupName?: string | null;
  groupKind?: "zip" | "targz" | "tar" | "dir" | string | null;
  compression?: string | null;
  truncatedWarning?: string | null;
}

export interface ResolvedLogEntry {
  locator: string;
  displayName: string;
  rawEntryName: string;
  groupId?: string | null;
  groupName?: string | null;
  groupKind?: "zip" | "targz" | "tar" | "dir" | string | null;
  compression?: string | null;
  sourceSizeBytes: number;
}

export interface SkippedLogEntry {
  path: string;
  reason: string;
}

export interface ResolvedLogInputsResult {
  entries: ResolvedLogEntry[];
  skipped: SkippedLogEntry[];
  truncatedByLimit: boolean;
}

export interface FileLineTarget {
  filePath: string;
  lineNumbers: number[];
}

export interface LogScanResult {
  fileName: string;
  fileSizeBytes: number;
  totalLines: number;
  elapsedMs: number;
  totalErrorEvents: number;
  clusters: ErrorCluster[];
  compressedSizeBytes?: number | null;
  firstTimestamp?: string | null;
  lastTimestamp?: string | null;
  truncatedWarning?: string | null;
}

export interface ScanProgressEvent {
  bytesRead: number;
  totalBytes: number;
  linesScanned: number;
  clustersFound: number;
}

export interface SanitizeHit {
  ruleName: string;
  count: number;
}

export interface SanitizeResult {
  sanitizedText: string;
  totalHits: number;
  hits: SanitizeHit[];
}

export interface CodeSnippet {
  className: string;
  filePath: string;
  targetLine: number;
  startLine: number;
  endLine: number;
  code: string;
  mapperXmlPath: string | null;
  mapperXmlSnippet: string | null;
}

export interface DdlMatch {
  tableName: string;
  ddl: string;
}

export interface DiagnosisCase {
  id: string;
  createdAt: string;
  exceptionType: string;
  fingerprint: string;
  summary: string;
  rootCause: string;
  verifySql: string;
  replyTemplate: string;
  fullReport?: string;
  sanitizedStack?: string;
  note?: string;
}

export interface SqlGuardReport {
  totalSqlBlocks: number;
  allReadOnly: boolean;
  blockedStatements: string[];
  safeSqls: string[];
}

export interface PreparedContext {
  sanitized: SanitizeResult;
  codeSnippets: CodeSnippet[];
  ddlMatches: DdlMatch[];
  relatedCases: DiagnosisCase[];
  matchedProjects?: string[];
}

export interface ChatMessage {
  role: "user" | "assistant";
  content: string;
}

export interface DiagnosisFollowupTurn {
  id: string;
  question: string;
  answer: string;
  sqlGuard: SqlGuardReport | null;
  streaming: boolean;
  error?: string | null;
}

export type StreamChunkEvent =
  | { event: "delta"; data: { content: string } }
  | { event: "done"; data: { fullContent: string; sqlGuard: SqlGuardReport } }
  | { event: "error"; data: { message: string } };

export interface DemoWorkspaceInfo {
  logFilePath: string;
  projectPath: string;
  ddlPath: string;
  packagePrefix: string;
}

export interface LlmTestResult {
  ok: boolean;
  endpoint: string;
  model: string;
  latencyMs: number;
  replyPreview: string;
  message: string;
}

export interface LlmModelsResult {
  endpoint: string;
  models: string[];
}

export interface HighlightSpan {
  start: number;
  end: number;
  colorIndex: number;
}

export interface LogSearchMatch {
  lineNumber: number;
  content: string;
  ranges: HighlightSpan[];
  filePath?: string | null;
  fileName?: string | null;
  timestamp?: string | null;
}

export interface LogSearchResult {
  query: string;
  terms: string[];
  totalMatches: number;
  matchedLines: number;
  truncated: boolean;
  elapsedMs: number;
  matches: LogSearchMatch[];
  fairQuotaApplied?: boolean;
}

export interface LogContextLine {
  lineNumber: number;
  content: string;
  isTarget: boolean;
  ranges: HighlightSpan[];
}

export interface LogContextResult {
  targetLine: number;
  startLine: number;
  endLine: number;
  totalLines: number;
  hasMoreBefore: boolean;
  hasMoreAfter: boolean;
  lines: LogContextLine[];
}

export interface ExportLogResult {
  outputPath: string;
  exportedLines: number;
  matchedLines: number;
  fileSizeBytes: number;
}

export interface TraceTimelineSummary {
  traceId: string;
  totalEvents: number;
  errorEvents: number;
  warnEvents: number;
  firstTimestamp: string;
  lastTimestamp: string;
  firstErrorLine: number | null;
  firstErrorFilePath?: string | null;
  involvedFiles?: string[];
  sanitizedHits: number;
  truncated: boolean;
  timelinePreview: string;
}

export interface AiSearchFilterResult {
  query: string;
  level: string;
  excludeQuery: string;
  timeStart: string;
  timeEnd: string;
  useRegex: boolean;
  caseSensitive: boolean;
  explanation: string;
  warnings: string[];
  offlineFallback: boolean;
}

export interface SoftErrorGroupSummary {
  key: string;
  bizCode: string | null;
  bizMsg: string;
  sourceLocation: string | null;
  logLevel: string;
  count: number;
  ratio: number;
  firstSeen: string;
  lastSeen: string;
  sampleTraceIds: string[];
  sampleBizKeys: string[];
  sanitizedSamples: string[];
  occurrenceLines: number[];
  clusterId: string | null;
}

export interface SoftErrorAnalysisSummary {
  scopeLabel: string;
  totalScannedLines: number;
  totalSoftErrors: number;
  uniqueGroups: number;
  uniqueBizCodes: number;
  firstTimestamp: string;
  lastTimestamp: string;
  sanitizedHits: number;
  truncated: boolean;
  groups: SoftErrorGroupSummary[];
}

export interface ReleaseNoteItem {
  version: string;
  tagName: string;
  name: string;
  body: string;
  htmlUrl: string;
  publishedAt: string;
  prerelease: boolean;
}

export interface UpdateCheckResult {
  currentVersion: string;
  latestVersion: string | null;
  hasUpdate: boolean;
  releaseUrl: string;
  publishedAt: string | null;
  releaseNotes: string | null;
  recentReleases: ReleaseNoteItem[];
  statusMessage: string;
}

export interface PayloadViewerRequest {
  rawText: string;
  sourceLabel?: string;
  preferredKind?: "json" | "sql" | "auto";
  openEditor?: boolean;
}
