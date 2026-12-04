import { Channel, invoke } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type {
  AppConfig,
  DemoWorkspaceInfo,
  DiagnosisCase,
  ErrorCluster,
  LlmModelsResult,
  LlmTestResult,
  LogContextResult,
  LogScanResult,
  LogSearchResult,
  PreparedContext,
  ScanProgressEvent,
  StreamChunkEvent,
} from "../types";

export async function loadConfig(): Promise<AppConfig> {
  return invoke<AppConfig>("load_config");
}

export async function saveConfig(config: AppConfig): Promise<void> {
  return invoke("save_config", { config });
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
  rawText?: string | null;
  query: string;
  caseSensitive: boolean;
  useRegex: boolean;
  maxResults?: number;
}): Promise<LogSearchResult> {
  return invoke<LogSearchResult>("search_log_keywords", {
    filePath: params.filePath ?? null,
    rawText: params.rawText ?? null,
    query: params.query,
    caseSensitive: params.caseSensitive,
    useRegex: params.useRegex,
    maxResults: params.maxResults ?? 500,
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

export async function pickLogFile(): Promise<string | null> {
  const selected = await open({
    multiple: false,
    directory: false,
    title: "选择 Java 线上日志文件",
    filters: [
      { name: "日志文件", extensions: ["log", "txt", "out"] },
      { name: "所有文件", extensions: ["*"] },
    ],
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
