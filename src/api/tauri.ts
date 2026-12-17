import { Channel, invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import type {
  AiSearchFilterResult,
  AppConfig,
  ChatMessage,
  DemoWorkspaceInfo,
  DiagnosisCase,
  ErrorCluster,
  ExportLogResult,
  FileLineTarget,
  LlmModelsResult,
  LlmTestResult,
  LogContextResult,
  LogScanResult,
  LogSearchResult,
  PreparedContext,
  ResolvedLogInputsResult,
  ScanProgressEvent,
  SoftErrorAnalysisSummary,
  StreamChunkEvent,
  TraceTimelineSummary,
  UpdateCheckResult,
} from "../types";

export async function loadConfig(): Promise<AppConfig> {
  return invoke<AppConfig>("load_config");
}

export async function saveConfig(config: AppConfig): Promise<void> {
  return invoke("save_config", { config });
}

export async function resolveLogInputs(
  paths: string[]
): Promise<ResolvedLogInputsResult> {
  return invoke<ResolvedLogInputsResult>("resolve_log_inputs", { paths });
}

export async function scanLogFile(
  filePath: string,
  packagePrefix: string,
  maxClusters: number,
  onProgress: (evt: ScanProgressEvent) => void
): Promise<LogScanResult> {
  const channel = new Channel<ScanProgressEvent>();
  channel.onmessage = onProgress;
  return invoke<LogScanResult>("scan_log_file", {
    filePath,
    packagePrefix,
    maxClusters,
    onProgress: channel,
  });
}

export async function parsePastedLog(
  rawText: string,
  packagePrefix: string,
  maxClusters: number
): Promise<LogScanResult> {
  return invoke<LogScanResult>("parse_pasted_log", {
    rawText,
    packagePrefix,
    maxClusters,
  });
}

export async function searchLogKeywords(params: {
  filePath?: string | null;
  filePaths?: string[] | null;
  rawText?: string | null;
  query: string;
  caseSensitive: boolean;
  useRegex: boolean;
  maxResults?: number;
  level?: string | null;
  excludeQuery?: string | null;
  timeStart?: string | null;
  timeEnd?: string | null;
}): Promise<LogSearchResult> {
  return invoke<LogSearchResult>("search_log_keywords", {
    filePath: params.filePath ?? null,
    filePaths: params.filePaths ?? null,
    rawText: params.rawText ?? null,
    query: params.query,
    caseSensitive: params.caseSensitive,
    useRegex: params.useRegex,
    maxResults: params.maxResults ?? 500,
    level: params.level || null,
    excludeQuery: params.excludeQuery || null,
    timeStart: params.timeStart || null,
    timeEnd: params.timeEnd || null,
  });
}

export async function loadLogLinesByNumbers(params: {
  filePath?: string | null;
  fileTargets?: FileLineTarget[] | null;
  rawText?: string | null;
  lineNumbers: number[];
  highlightQuery?: string | null;
  totalCount?: number | null;
}): Promise<LogSearchResult> {
  return invoke<LogSearchResult>("load_log_lines_by_numbers", {
    filePath: params.filePath ?? null,
    fileTargets: params.fileTargets ?? null,
    rawText: params.rawText ?? null,
    lineNumbers: params.lineNumbers,
    highlightQuery: params.highlightQuery ?? null,
    totalCount: params.totalCount ?? null,
  });
}

export async function exportLogLinesByNumbers(params: {
  filePath?: string | null;
  fileTargets?: FileLineTarget[] | null;
  rawText?: string | null;
  lineNumbers: number[];
  contextRadius: number;
  outputPath: string;
}): Promise<ExportLogResult> {
  return invoke<ExportLogResult>("export_log_lines_by_numbers", {
    filePath: params.filePath ?? null,
    fileTargets: params.fileTargets ?? null,
    rawText: params.rawText ?? null,
    lineNumbers: params.lineNumbers,
    contextRadius: params.contextRadius,
    outputPath: params.outputPath,
  });
}

export async function readLogContext(params: {
  filePath?: string | null;
  rawText?: string | null;
  targetLine: number;
  beforeLines: number;
  afterLines: number;
  query?: string | null;
  caseSensitive: boolean;
  useRegex: boolean;
}): Promise<LogContextResult> {
  return invoke<LogContextResult>("read_log_context", {
    filePath: params.filePath ?? null,
    rawText: params.rawText ?? null,
    targetLine: params.targetLine,
    beforeLines: params.beforeLines,
    afterLines: params.afterLines,
    query: params.query ?? null,
    caseSensitive: params.caseSensitive,
    useRegex: params.useRegex,
  });
}

export async function pickSaveLogPath(
  defaultFileName: string
): Promise<string | null> {
  const selected = await save({
    title: "导出精简日志",
    defaultPath: defaultFileName,
    filters: [
      { name: "日志文件", extensions: ["log", "txt"] },
      { name: "所有文件", extensions: ["*"] },
    ],
  });
  return typeof selected === "string" ? selected : null;
}

export async function exportFilteredLog(params: {
  filePath?: string | null;
  filePaths?: string[] | null;
  rawText?: string | null;
  query: string;
  caseSensitive: boolean;
  useRegex: boolean;
  level?: string | null;
  excludeQuery?: string | null;
  timeStart?: string | null;
  timeEnd?: string | null;
  contextRadius: number;
  outputPath: string;
}): Promise<ExportLogResult> {
  return invoke<ExportLogResult>("export_filtered_log", {
    filePath: params.filePath ?? null,
    filePaths: params.filePaths ?? null,
    rawText: params.rawText ?? null,
    query: params.query,
    caseSensitive: params.caseSensitive,
    useRegex: params.useRegex,
    level: params.level || null,
    excludeQuery: params.excludeQuery || null,
    timeStart: params.timeStart || null,
    timeEnd: params.timeEnd || null,
    contextRadius: params.contextRadius,
    outputPath: params.outputPath,
  });
}

export async function exportLogSnippet(
  text: string,
  outputPath: string
): Promise<ExportLogResult> {
  return invoke<ExportLogResult>("export_log_snippet", {
    text,
    outputPath,
  });
}

export async function prepareDiagnosisContext(
  cluster: ErrorCluster,
  config: AppConfig
): Promise<PreparedContext> {
  return invoke<PreparedContext>("prepare_diagnosis_context", {
    cluster,
    config,
  });
}

export async function getDefaultPrompt(): Promise<string> {
  return invoke<string>("get_default_prompt");
}

export async function listLlmModels(
  config: AppConfig
): Promise<LlmModelsResult> {
  return invoke<LlmModelsResult>("list_llm_models", { config });
}

export async function testLlmConnection(
  config: AppConfig
): Promise<LlmTestResult> {
  return invoke<LlmTestResult>("test_llm_connection", { config });
}

export async function startAiDiagnosis(
  cluster: ErrorCluster,
  context: PreparedContext,
  config: AppConfig,
  onEvent: (evt: StreamChunkEvent) => void
): Promise<void> {
  const channel = new Channel<StreamChunkEvent>();
  channel.onmessage = onEvent;
  return invoke("start_ai_diagnosis", {
    cluster,
    context,
    config,
    onEvent: channel,
  });
}

export async function startDiagnosisFollowup(
  cluster: ErrorCluster,
  context: PreparedContext,
  history: ChatMessage[],
  question: string,
  config: AppConfig,
  onEvent: (evt: StreamChunkEvent) => void
): Promise<void> {
  const channel = new Channel<StreamChunkEvent>();
  channel.onmessage = onEvent;
  return invoke("start_diagnosis_followup", {
    cluster,
    context,
    history,
    question,
    config,
    onEvent: channel,
  });
}

export async function prepareTraceTimeline(params: {
  filePath?: string | null;
  filePaths?: string[] | null;
  rawText?: string | null;
  traceId: string;
}): Promise<TraceTimelineSummary> {
  return invoke<TraceTimelineSummary>("prepare_trace_timeline", {
    filePath: params.filePath ?? null,
    filePaths: params.filePaths ?? null,
    rawText: params.rawText ?? null,
    traceId: params.traceId,
  });
}

export async function startTraceAiAnalysis(
  summary: TraceTimelineSummary,
  config: AppConfig,
  onEvent: (evt: StreamChunkEvent) => void
): Promise<void> {
  const channel = new Channel<StreamChunkEvent>();
  channel.onmessage = onEvent;
  return invoke("start_trace_ai_analysis", {
    summary,
    config,
    onEvent: channel,
  });
}

export async function generateAiSearchFilter(params: {
  filePath?: string | null;
  filePaths?: string[] | null;
  rawText?: string | null;
  naturalQuery: string;
  topExceptions: string[];
  config: AppConfig;
}): Promise<AiSearchFilterResult> {
  return invoke<AiSearchFilterResult>("generate_ai_search_filter", {
    filePath: params.filePath ?? null,
    filePaths: params.filePaths ?? null,
    rawText: params.rawText ?? null,
    naturalQuery: params.naturalQuery,
    topExceptions: params.topExceptions,
    config: params.config,
  });
}

export async function startGlobalAiTriage(
  scanResult: LogScanResult,
  config: AppConfig,
  onEvent: (evt: StreamChunkEvent) => void
): Promise<void> {
  const channel = new Channel<StreamChunkEvent>();
  channel.onmessage = onEvent;
  return invoke("start_global_ai_triage", {
    scanResult,
    config,
    onEvent: channel,
  });
}

export async function prepareSoftErrorSummaryFromClusters(
  scanResult: LogScanResult
): Promise<SoftErrorAnalysisSummary> {
  return invoke<SoftErrorAnalysisSummary>(
    "prepare_soft_error_summary_from_clusters",
    { scanResult }
  );
}

export async function startSoftErrorAiSummary(
  summary: SoftErrorAnalysisSummary,
  config: AppConfig,
  onEvent: (evt: StreamChunkEvent) => void
): Promise<void> {
  const channel = new Channel<StreamChunkEvent>();
  channel.onmessage = onEvent;
  return invoke("start_soft_error_ai_summary", {
    summary,
    config,
    onEvent: channel,
  });
}

export async function listCases(): Promise<DiagnosisCase[]> {
  return invoke<DiagnosisCase[]>("list_cases");
}

export async function saveCase(
  diagnosisCase: DiagnosisCase
): Promise<DiagnosisCase[]> {
  return invoke<DiagnosisCase[]>("save_case", { case: diagnosisCase });
}

export async function deleteCase(caseId: string): Promise<DiagnosisCase[]> {
  return invoke<DiagnosisCase[]>("delete_case", { caseId });
}

export async function setupDemoWorkspace(): Promise<DemoWorkspaceInfo> {
  return invoke<DemoWorkspaceInfo>("setup_demo_workspace");
}

export async function getAppVersion(): Promise<string> {
  try {
    return await invoke<string>("get_app_version");
  } catch {
    return "0.1.3";
  }
}

export async function checkAppUpdates(): Promise<UpdateCheckResult> {
  return invoke<UpdateCheckResult>("check_app_updates");
}

export async function openExternalUrl(url: string): Promise<void> {
  try {
    await invoke("open_external_url", { url });
  } catch (err) {
    if (typeof window !== "undefined") {
      window.open(url, "_blank", "noopener,noreferrer");
      return;
    }
    throw err;
  }
}

export async function pickLogFiles(): Promise<string[]> {
  const selected = (await open({
    multiple: true,
    directory: false,
    title: "选择 Java 线上日志或压缩包（支持 .log / .gz / .zip / .tar.gz 多选）",
    filters: [
      {
        name: "日志与压缩包",
        extensions: ["log", "txt", "out", "gz", "zip", "tgz", "tar"],
      },
      { name: "所有文件", extensions: ["*"] },
    ],
  })) as string | string[] | null;
  if (typeof selected === "string") {
    return selected.trim() ? [selected] : [];
  }
  if (Array.isArray(selected)) {
    return selected.filter((p): p is string => typeof p === "string" && Boolean(p.trim()));
  }
  return [];
}

export async function pickLogDirectory(): Promise<string | null> {
  const selected = await open({
    multiple: false,
    directory: true,
    title: "选择日志切片所在目录（自动递归识别 .log / .gz / .zip）",
  });
  return typeof selected === "string" ? selected : null;
}

export async function pickDirectory(title: string): Promise<string | null> {
  const selected = await open({
    multiple: false,
    directory: true,
    title,
  });
  return typeof selected === "string" ? selected : null;
}

export async function pickSqlFile(): Promise<string | null> {
  const selected = await open({
    multiple: false,
    directory: false,
    title: "选择表结构 schema.sql 文件",
    filters: [{ name: "SQL 文件", extensions: ["sql"] }],
  });
  return typeof selected === "string" ? selected : null;
}
