<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from "vue";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Settings,
  BookOpen,
  Shield,
  ChevronDown,
  RefreshCw,
  Check,
  Search,
  Minus,
  Square,
  Copy,
  X,
  FolderGit2,
  Layers,
  Sparkles,
  FileSearch,
  PanelLeftClose,
  PanelLeftOpen,
  Braces,
} from "lucide-vue-next";
import LogDropZone from "./components/LogDropZone.vue";
import ErrorClusterList from "./components/ErrorClusterList.vue";
import DiagnosisPanel from "./components/DiagnosisPanel.vue";
import LogSearchPanel from "./components/LogSearchPanel.vue";
import SettingsModal from "./components/SettingsModal.vue";
import CaseDrawer from "./components/CaseDrawer.vue";
import TraceAnalysisDrawer from "./components/TraceAnalysisDrawer.vue";
import GlobalTriageDrawer from "./components/GlobalTriageDrawer.vue";
import PayloadViewerModal from "./components/PayloadViewerModal.vue";
import {
  checkAppUpdates,
  deleteCase,
  getAppVersion,
  listCases,
  listLlmModels,
  loadConfig,
  parsePastedLog,
  pickLogDirectory,
  pickLogFiles,
  prepareDiagnosisContext,
  prepareSoftErrorSummaryFromClusters,
  prepareTraceTimeline,
  resolveLogInputs,
  saveCase,
  saveConfig,
  scanLogFile,
  setupDemoWorkspace,
  startAiDiagnosis,
  startDiagnosisFollowup,
  startGlobalAiTriage,
  startSoftErrorAiSummary,
  startTraceAiAnalysis,
} from "./api/tauri";
import {
  getPresetModelsForBaseUrl,
  isLocalBaseUrl,
} from "./constants/models";
import { applyTheme, getInitialTheme, normalizeTheme } from "./utils/theme";
import { extractFileBaseName } from "./utils/fileColors";
import { extractPayloads } from "./utils/payloadFormatter";
import type {
  AppConfig,
  ChatMessage,
  DiagnosisCase,
  DiagnosisFollowupTurn,
  ErrorCluster,
  FileClusterSource,
  LogScanResult,
  LogSourceEntry,
  PayloadViewerRequest,
  PreparedContext,
  ProjectProfile,
  ScanProgressEvent,
  SettingsTab,
  SoftErrorAnalysisSummary,
  SqlGuardReport,
  TraceTimelineSummary,
  UpdateCheckResult,
} from "./types";

const config = ref<AppConfig>({
  projectPath: "",
  ddlPath: "",
  packagePrefix: "com.bosssoft",
  apiBaseUrl: "https://api.deepseek.com/v1",
  apiKey: "",
  modelName: "deepseek-chat",
  maxClusters: 50,
  theme: getInitialTheme(),
  customPrompt: "",
  projects: [],
  activeProjectId: "auto",
  autoCheckUpdate: true,
});

const isMac =
  typeof navigator !== "undefined" &&
  (/Mac/i.test(navigator.platform) || /Mac OS/i.test(navigator.userAgent));
const isWindows =
  typeof navigator !== "undefined" &&
  (/Win/i.test(navigator.platform) || /Windows/i.test(navigator.userAgent));

const isMaximized = ref(false);
let unlistenResize: (() => void) | null = null;

async function handleWindowMinimize() {
  try {
    await getCurrentWindow().minimize();
  } catch (err) {
    console.warn("window minimize unavailable:", err);
  }
}

async function handleWindowToggleMaximize() {
  try {
    const win = getCurrentWindow();
    await win.toggleMaximize();
    isMaximized.value = await win.isMaximized();
  } catch (err) {
    console.warn("window toggleMaximize unavailable:", err);
  }
}

async function handleWindowClose() {
  try {
    await getCurrentWindow().close();
  } catch (err) {
    console.warn("window close unavailable:", err);
  }
}

const settingsOpen = ref(false);
const settingsInitialTab = ref<SettingsTab>("general");
const appVersion = ref("0.1.3");
const updateInfo = ref<UpdateCheckResult | null>(null);
const checkingUpdate = ref(false);
const updateError = ref<string | null>(null);
const hasAppUpdate = computed(() =>
  Boolean(updateInfo.value?.hasUpdate && updateInfo.value?.latestVersion)
);

function openSettings(tab: SettingsTab = "general") {
  settingsInitialTab.value = tab;
  settingsOpen.value = true;
}

async function runCheckUpdates(silent = false) {
  if (checkingUpdate.value) return;
  checkingUpdate.value = true;
  if (!silent) {
    updateError.value = null;
  }
  try {
    const res = await checkAppUpdates();
    updateInfo.value = res;
    updateError.value = null;
  } catch (err) {
    if (!silent) {
      updateError.value = String(err);
    } else {
      console.warn("silent update check skipped:", err);
    }
  } finally {
    checkingUpdate.value = false;
  }
}

async function handleToggleAutoCheckUpdate(enabled: boolean) {
  const next: AppConfig = {
    ...config.value,
    autoCheckUpdate: enabled,
  };
  config.value = next;
  try {
    await saveConfig(next);
    showToast(enabled ? "已开启启动时自动检查更新" : "已关闭启动时自动检查更新");
  } catch (err) {
    showToast(`保存自动检查设置失败：${String(err)}`);
  }
}

const casesOpen = ref(false);
const cases = ref<DiagnosisCase[]>([]);

const payloadViewerOpen = ref(false);
const payloadViewerRequest = ref<PayloadViewerRequest | null>(null);

function handleOpenPayloadViewer(req: PayloadViewerRequest) {
  payloadViewerRequest.value = { ...req };
  payloadViewerOpen.value = true;
}

function handleOpenPayloadViewerFromToolbar() {
  const candidate = logSearchPanelRef.value?.getInspectablePayload() ?? null;
  if (candidate && candidate.rawText.trim()) {
    const extracted = extractPayloads(candidate.rawText);
    if (extracted.length > 0) {
      handleOpenPayloadViewer({ ...candidate, openEditor: false });
      return;
    }
  }
  handleOpenPayloadViewer({
    rawText: "",
    sourceLabel: "手动粘贴分析",
    openEditor: true,
  });
}

async function handleSearchValueFromPayload(keyword: string) {
  const trimmed = keyword.trim();
  if (!trimmed) return;
  payloadViewerOpen.value = false;
  if (logSources.value.length === 0) {
    showToast("请先导入日志后再执行关键字检索");
    return;
  }
  workspaceMode.value = "search";
  await nextTick();
  await logSearchPanelRef.value?.searchByKeyword(trimmed);
  showToast(`已回填检索：${trimmed}`);
}

const modelMenuOpen = ref(false);
const modelMenuRef = ref<HTMLElement | null>(null);
const modelFilter = ref("");
const quickRemoteModels = ref<string[]>([]);
const quickModelsLoading = ref(false);

const isOnlineLlmConfigured = computed(
  () =>
    Boolean(config.value.apiKey.trim()) ||
    isLocalBaseUrl(config.value.apiBaseUrl)
);

const quickModelOptions = computed(() => {
  const baseList =
    quickRemoteModels.value.length > 0
      ? quickRemoteModels.value
      : getPresetModelsForBaseUrl(config.value.apiBaseUrl);
  const seen = new Set<string>();
  const list: string[] = [];
  for (const m of baseList) {
    const trimmed = m.trim();
    if (trimmed && !seen.has(trimmed)) {
      seen.add(trimmed);
      list.push(trimmed);
    }
  }
  const current = config.value.modelName.trim();
  if (current && !seen.has(current)) {
    list.unshift(current);
  }
  const q = modelFilter.value.trim().toLowerCase();
  if (!q) return list;
  return list.filter((m) => m.toLowerCase().includes(q));
});

const projectMenuOpen = ref(false);
const projectMenuRef = ref<HTMLElement | null>(null);

const activeProjectLabel = computed(() => {
  const list = config.value.projects ?? [];
  if (list.length === 0) {
    return "未配置项目";
  }
  const activeId = config.value.activeProjectId || "auto";
  if (activeId === "auto") {
    return list.length === 1
      ? list[0].name
      : `自动匹配 (${list.length}个项目)`;
  }
  const found = list.find((p) => p.id === activeId);
  return found ? found.name : `自动匹配 (${list.length}个项目)`;
});

const effectivePackagePrefix = computed(() => {
  const list = config.value.projects ?? [];
  if (list.length === 0) {
    return config.value.packagePrefix || "com.bosssoft";
  }
  const activeId = config.value.activeProjectId || "auto";
  if (activeId === "auto") {
    const merged = Array.from(
      new Set(
        list
          .flatMap((p) => p.packagePrefix.split(/[,;\n]/))
          .map((s) => s.trim())
          .filter(Boolean)
      )
    );
    return merged.length > 0
      ? merged.join(",")
      : config.value.packagePrefix || "com.bosssoft";
  }
  const found = list.find((p) => p.id === activeId);
  return (
    found?.packagePrefix.trim() ||
    config.value.packagePrefix ||
    "com.bosssoft"
  );
});

const SIDEBAR_STORAGE_KEY = "logpilot-sidebar-collapsed";
const sidebarCollapsed = ref<boolean>(loadSidebarCollapsed());

function loadSidebarCollapsed(): boolean {
  try {
    return window.localStorage.getItem(SIDEBAR_STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

function toggleSidebar() {
  sidebarCollapsed.value = !sidebarCollapsed.value;
  try {
    window.localStorage.setItem(
      SIDEBAR_STORAGE_KEY,
      sidebarCollapsed.value ? "1" : "0"
    );
  } catch {
    // ignore storage errors
  }
}

function handleGlobalKeydown(e: KeyboardEvent) {
  if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "b") {
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA") return;
    e.preventDefault();
    toggleSidebar();
  }
}

const workspaceMode = ref<"diagnosis" | "search">("diagnosis");
const logSources = ref<LogSourceEntry[]>([]);
const activeScope = ref<string>("all");
const diagnosisPanelRef = ref<InstanceType<typeof DiagnosisPanel> | null>(null);
const logSearchPanelRef = ref<InstanceType<typeof LogSearchPanel> | null>(null);
let nextSourceSeq = 0;

const dragging = ref(false);
const scanning = ref(false);
const scanningLabel = ref<string | null>(null);
const scanProgress = ref<ScanProgressEvent | null>(null);

const TS_PREFIX_RE = /^\d{4}-\d{2}-\d{2}/;

function pickEarlierTimestamp(a: string, b: string): string {
  const av = TS_PREFIX_RE.test(a);
  const bv = TS_PREFIX_RE.test(b);
  if (av && bv) return a <= b ? a : b;
  return av ? a : b;
}

function pickLaterTimestamp(a: string, b: string): string {
  const av = TS_PREFIX_RE.test(a);
  const bv = TS_PREFIX_RE.test(b);
  if (av && bv) return a >= b ? a : b;
  return av ? a : b;
}

function normalizePathKey(path: string): string {
  const trimmed = path.trim().replace(/\\/g, "/");
  return isWindows ? trimmed.toLowerCase() : trimmed;
}

const GROUP_SCOPE_PREFIX = "group:";

const scopedLogSources = computed<LogSourceEntry[]>(() => {
  if (logSources.value.length === 0) return [];
  if (activeScope.value === "all") return logSources.value;
  if (activeScope.value.startsWith(GROUP_SCOPE_PREFIX)) {
    const gid = activeScope.value.slice(GROUP_SCOPE_PREFIX.length);
    const matched = logSources.value.filter((s) => s.groupId === gid);
    return matched.length > 0 ? matched : logSources.value;
  }
  const found = logSources.value.find((s) => s.id === activeScope.value);
  return found ? [found] : logSources.value;
});

const scanResult = computed<LogScanResult | null>(() => {
  const sources = scopedLogSources.value;
  if (sources.length === 0) return null;

  if (sources.length === 1) {
    const src = sources[0];
    return {
      ...src.scanResult,
      clusters: src.scanResult.clusters.map((c) => ({
        ...c,
        fileSources: [
          {
            fileId: src.id,
            filePath: src.filePath,
            fileName: src.fileName,
            colorIndex: src.colorIndex,
            count: c.count,
            occurrenceLines: c.occurrenceLines ?? [],
          },
        ],
      })),
    };
  }

  let fileSizeBytes = 0;
  let totalLines = 0;
  let elapsedMs = 0;
  let totalErrorEvents = 0;
  const mergedMap = new Map<string, ErrorCluster>();

  for (const src of sources) {
    fileSizeBytes += src.scanResult.fileSizeBytes;
    totalLines += src.scanResult.totalLines;
    elapsedMs += src.scanResult.elapsedMs;
    totalErrorEvents += src.scanResult.totalErrorEvents;

    for (const c of src.scanResult.clusters) {
      const fileSource: FileClusterSource = {
        fileId: src.id,
        filePath: src.filePath,
        fileName: src.fileName,
        colorIndex: src.colorIndex,
        count: c.count,
        occurrenceLines: c.occurrenceLines ?? [],
      };
      const existing = mergedMap.get(c.fingerprint);
      if (!existing) {
        mergedMap.set(c.fingerprint, {
          ...c,
          occurrenceLines: [...(c.occurrenceLines ?? [])],
          fileSources: [fileSource],
        });
      } else {
        existing.count += c.count;
        existing.firstSeen = pickEarlierTimestamp(existing.firstSeen, c.firstSeen);
        existing.lastSeen = pickLaterTimestamp(existing.lastSeen, c.lastSeen);
        if (!existing.sampleTraceId && c.sampleTraceId) {
          existing.sampleTraceId = c.sampleTraceId;
        }
        if (!existing.businessFrame && c.businessFrame) {
          existing.businessFrame = c.businessFrame;
        }
        existing.fileSources = [...(existing.fileSources ?? []), fileSource];
      }
    }
  }

  const mergedClusters = Array.from(mergedMap.values()).sort((a, b) => {
    if (b.count !== a.count) return b.count - a.count;
    return b.lastSeen.localeCompare(a.lastSeen);
  });

  const scopeLabel = activeScope.value.startsWith(GROUP_SCOPE_PREFIX)
    ? `${sources[0]?.groupName || "归档分组"} (${sources.length} 切片)`
    : `全部文件 (${sources.length})`;

  return {
    fileName: scopeLabel,
    fileSizeBytes,
    totalLines,
    elapsedMs,
    totalErrorEvents,
    clusters: mergedClusters,
  };
});

const currentLogFilePath = computed<string | null>(() => {
  const firstFile = scopedLogSources.value.find((s) => s.filePath);
  return firstFile?.filePath ?? null;
});

const currentRawLogText = computed<string | null>(() => {
  const pasteSrc = scopedLogSources.value.find((s) => s.kind === "paste" && s.rawText);
  return pasteSrc?.rawText ?? null;
});

const softErrorClusterCount = computed<number>(() => {
  const clusters = scanResult.value?.clusters ?? [];
  return clusters.filter(
    (c) =>
      c.clusterKind === "soft_biz_error" ||
      c.clusterKind === "app_error" ||
      c.exceptionType === "ApplicationErrorLog"
  ).length;
});

const selectedCluster = ref<ErrorCluster | null>(null);
const preparedContext = ref<PreparedContext | null>(null);
const preparing = ref(false);
const diagnosing = ref(false);
const markdownReport = ref("");
const sqlGuard = ref<SqlGuardReport | null>(null);
const followupTurns = ref<DiagnosisFollowupTurn[]>([]);
const followupLoading = ref(false);

const traceDrawerOpen = ref(false);
const traceTargetId = ref("");
const tracePreparing = ref(false);
const traceAnalyzing = ref(false);
const traceSummary = ref<TraceTimelineSummary | null>(null);
const traceMarkdown = ref("");
const traceSqlGuard = ref<SqlGuardReport | null>(null);
const traceError = ref<string | null>(null);

const triageDrawerOpen = ref(false);
const triageAnalyzing = ref(false);
const triageMarkdown = ref("");
const triageError = ref<string | null>(null);

const softSummaryPreparing = ref(false);
const softSummaryAnalyzing = ref(false);
const softSummaryData = ref<SoftErrorAnalysisSummary | null>(null);
const softSummaryMarkdown = ref("");
const softSummaryError = ref<string | null>(null);
const softSummarySourceKey = ref<string>("");

const toastMessage = ref<string | null>(null);

let unlistenDragDrop: (() => void) | null = null;

function showToast(msg: string) {
  toastMessage.value = msg;
  setTimeout(() => {
    if (toastMessage.value === msg) toastMessage.value = null;
  }, 3500);
}

function handleDocMouseDown(e: MouseEvent) {
  const target = e.target as Node;
  if (modelMenuOpen.value && modelMenuRef.value && !modelMenuRef.value.contains(target)) {
    modelMenuOpen.value = false;
  }
  if (projectMenuOpen.value && projectMenuRef.value && !projectMenuRef.value.contains(target)) {
    projectMenuOpen.value = false;
  }
}

function toggleProjectMenu() {
  if ((config.value.projects ?? []).length === 0) {
    openSettings("projects");
    return;
  }
  modelMenuOpen.value = false;
  projectMenuOpen.value = !projectMenuOpen.value;
}

async function handleQuickSelectProject(projectId: string) {
  projectMenuOpen.value = false;
  if (projectId === (config.value.activeProjectId || "auto")) return;
  const targetProject = (config.value.projects ?? []).find(
    (p) => p.id === projectId
  );
  const next: AppConfig = {
    ...config.value,
    activeProjectId: projectId,
    projectPath: targetProject?.projectPath ?? config.value.projectPath,
    ddlPath: targetProject?.ddlPath ?? config.value.ddlPath,
    packagePrefix: targetProject?.packagePrefix ?? config.value.packagePrefix,
  };
  config.value = next;
  await saveConfig(next);
  showToast(
    projectId === "auto"
      ? "已切换为自动匹配全部项目"
      : `已切换当前项目：${targetProject?.name ?? projectId}`
  );
  if (selectedCluster.value) {
    await handleSelectCluster(selectedCluster.value);
  }
}

async function fetchQuickModels() {
  if (!isOnlineLlmConfigured.value) return;
  quickModelsLoading.value = true;
  try {
    const res = await listLlmModels(config.value);
    quickRemoteModels.value = res.models;
  } catch (err) {
    showToast(`拉取模型列表失败：${String(err)}`);
  } finally {
    quickModelsLoading.value = false;
  }
}

function toggleModelMenu() {
  if (!isOnlineLlmConfigured.value) {
    openSettings("ai");
    return;
  }
  projectMenuOpen.value = false;
  modelMenuOpen.value = !modelMenuOpen.value;
  if (modelMenuOpen.value) {
    modelFilter.value = "";
  }
}

async function handleQuickSelectModel(modelName: string) {
  modelMenuOpen.value = false;
  if (modelName === config.value.modelName) return;
  const next = { ...config.value, modelName };
  config.value = next;
  await saveConfig(next);
  showToast(`已切换模型：${modelName}`);
}

onMounted(async () => {
  document.addEventListener("mousedown", handleDocMouseDown);
  window.addEventListener("keydown", handleGlobalKeydown);
  try {
    const [loaded, ver] = await Promise.all([loadConfig(), getAppVersion()]);
    appVersion.value = ver;
    config.value = {
      ...loaded,
      theme: normalizeTheme(loaded.theme),
      customPrompt: loaded.customPrompt ?? "",
      projects: loaded.projects ?? [],
      activeProjectId: loaded.activeProjectId || "auto",
      autoCheckUpdate: loaded.autoCheckUpdate ?? true,
    };
    applyTheme(config.value.theme, true);
    cases.value = await listCases();
    if (config.value.autoCheckUpdate !== false) {
      void runCheckUpdates(true);
    }
  } catch (err) {
    console.error("init error:", err);
  }

  try {
    unlistenDragDrop = await getCurrentWebview().onDragDropEvent((event) => {
      if (event.payload.type === "over") {
        dragging.value = true;
      } else if (event.payload.type === "drop") {
        dragging.value = false;
        const paths = event.payload.paths;
        if (paths && paths.length > 0) {
          void handleAppendLogFiles(paths);
        }
      } else {
        dragging.value = false;
      }
    });
  } catch (err) {
    console.warn("dragDrop listener unavailable in browser preview:", err);
  }
  if (isWindows) {
    try {
      const win = getCurrentWindow();
      isMaximized.value = await win.isMaximized();
      unlistenResize = await win.onResized(async () => {
        try {
          isMaximized.value = await win.isMaximized();
        } catch {
          // ignore
        }
      });
    } catch (err) {
      console.warn("window state listener unavailable:", err);
    }
  }
});

onUnmounted(() => {
  document.removeEventListener("mousedown", handleDocMouseDown);
  window.removeEventListener("keydown", handleGlobalKeydown);
  if (unlistenDragDrop) unlistenDragDrop();
  if (unlistenResize) unlistenResize();
});

async function handleSaveConfig(next: AppConfig) {
  const prev = config.value;
  const contextChanged =
    prev.projectPath !== next.projectPath ||
    prev.ddlPath !== next.ddlPath ||
    prev.packagePrefix !== next.packagePrefix ||
    prev.activeProjectId !== next.activeProjectId ||
    JSON.stringify(prev.projects ?? []) !== JSON.stringify(next.projects ?? []);
  const endpointChanged =
    prev.apiBaseUrl !== next.apiBaseUrl || prev.apiKey !== next.apiKey;

  config.value = {
    ...next,
    theme: normalizeTheme(next.theme),
    customPrompt: next.customPrompt ?? "",
    projects: next.projects ?? [],
    activeProjectId: next.activeProjectId || "auto",
    autoCheckUpdate: next.autoCheckUpdate ?? config.value.autoCheckUpdate ?? true,
  };
  applyTheme(config.value.theme, true);
  if (endpointChanged) {
    quickRemoteModels.value = [];
  }
  await saveConfig(config.value);
  showToast("配置已保存至本机");
  if (contextChanged && selectedCluster.value) {
    await handleSelectCluster(selectedCluster.value);
  }
}

async function handlePickFile() {
  const paths = await pickLogFiles();
  if (paths.length > 0) {
    await handleAppendLogFiles(paths);
  }
}

async function handlePickFolder() {
  const dir = await pickLogDirectory();
  if (dir) {
    await handleAppendLogFiles([dir]);
  }
}

function compareTimestampAwareSliceOrder(a: LogSourceEntry, b: LogSourceEntry): number {
  const tsA = a.scanResult.firstTimestamp ?? "";
  const tsB = b.scanResult.firstTimestamp ?? "";
  const validA = TS_PREFIX_RE.test(tsA);
  const validB = TS_PREFIX_RE.test(tsB);
  if (validA && validB && tsA !== tsB) {
    return tsA < tsB ? -1 : 1;
  }
  return 0;
}

async function handleAppendLogFiles(rawPaths: string[]) {
  const cleanRaw = rawPaths.map((p) => p.trim()).filter(Boolean);
  if (cleanRaw.length === 0) return;

  const hadFilesBefore = logSources.value.length > 0;
  scanning.value = true;
  scanningLabel.value = "正在识别并流式展开日志 / 压缩包 / 目录...";
  scanProgress.value = null;

  let resolvedEntries = [] as Awaited<ReturnType<typeof resolveLogInputs>>["entries"];
  let skippedEntries = [] as Awaited<ReturnType<typeof resolveLogInputs>>["skipped"];
  let truncatedByLimit = false;

  try {
    const resolved = await resolveLogInputs(cleanRaw);
    resolvedEntries = resolved.entries;
    skippedEntries = resolved.skipped ?? [];
    truncatedByLimit = Boolean(resolved.truncatedByLimit);
  } catch (err) {
    scanning.value = false;
    scanningLabel.value = null;
    showToast(`展开日志文件失败：${String(err)}`);
    return;
  }

  const existingKeys = new Set(
    logSources.value
      .filter((s) => s.filePath)
      .map((s) => normalizePathKey(s.filePath!))
  );
  const batchSeen = new Set<string>();
  const uniqueEntries: typeof resolvedEntries = [];
  let skippedDup = 0;

  for (const entry of resolvedEntries) {
    const locator = entry.locator.trim();
    if (!locator) continue;
    const key = normalizePathKey(locator);
    if (existingKeys.has(key) || batchSeen.has(key)) {
      skippedDup += 1;
      continue;
    }
    batchSeen.add(key);
    uniqueEntries.push(entry);
  }

  if (uniqueEntries.length === 0) {
    scanning.value = false;
    scanningLabel.value = null;
    if (skippedDup > 0) {
      showToast("所选日志切片已在当前列表中（已自动去重）");
    } else if (skippedEntries.length > 0) {
      showToast(
        `未找到可解析的日志条目（已跳过 ${skippedEntries.length} 项：${skippedEntries[0].reason}）`
      );
    } else {
      showToast("所选路径或压缩包中未发现可解析的日志文件");
    }
    return;
  }

  triageMarkdown.value = "";
  triageError.value = null;
  triageAnalyzing.value = false;
  softSummaryData.value = null;
  softSummaryMarkdown.value = "";
  softSummaryError.value = null;
  softSummaryAnalyzing.value = false;
  softSummarySourceKey.value = "";

  const addedEntries: LogSourceEntry[] = [];
  const failedNames: string[] = [];
  let truncatedWarningCount = 0;

  try {
    for (let i = 0; i < uniqueEntries.length; i++) {
      const entry = uniqueEntries[i];
      const baseName = entry.displayName || extractFileBaseName(entry.locator);
      const compTag = entry.compression ? ` [${entry.compression.toUpperCase()}]` : "";
      scanningLabel.value =
        uniqueEntries.length > 1
          ? `正在流式解析 (${i + 1}/${uniqueEntries.length})：${baseName}${compTag}`
          : `正在流式解析：${baseName}${compTag}`;
      scanProgress.value = null;
      try {
        const res = await scanLogFile(
          entry.locator,
          effectivePackagePrefix.value,
          config.value.maxClusters,
          (evt) => {
            scanProgress.value = evt;
          }
        );
        if (res.truncatedWarning) {
          truncatedWarningCount += 1;
        }
        const seq = nextSourceSeq++;
        addedEntries.push({
          id: `file_${Date.now()}_${seq}`,
          kind: "file",
          filePath: entry.locator,
          rawText: null,
          fileName: entry.displayName || res.fileName || baseName,
          colorIndex: seq,
          scanResult: res,
          groupId: entry.groupId ?? null,
          groupName: entry.groupName ?? null,
          groupKind: entry.groupKind ?? null,
          compression: entry.compression ?? null,
          truncatedWarning: res.truncatedWarning ?? null,
        });
      } catch (err) {
        console.error(`scan failed for ${entry.locator}:`, err);
        failedNames.push(`${baseName}（${String(err)}）`);
      }
    }

    if (addedEntries.length > 0) {
      // Preserve natural order from backend, refining slices within the same group by actual firstTimestamp when present
      const byGroup = new Map<string, LogSourceEntry[]>();
      const orderedAdded: LogSourceEntry[] = [];
      for (const item of addedEntries) {
        if (item.groupId) {
          const list = byGroup.get(item.groupId) ?? [];
          list.push(item);
          byGroup.set(item.groupId, list);
        }
      }
      const emittedGroups = new Set<string>();
      for (const item of addedEntries) {
        if (!item.groupId) {
          orderedAdded.push(item);
        } else if (!emittedGroups.has(item.groupId)) {
          emittedGroups.add(item.groupId);
          const groupItems = byGroup.get(item.groupId) ?? [];
          groupItems.sort(compareTimestampAwareSliceOrder);
          orderedAdded.push(...groupItems);
        }
      }

      logSources.value = [...logSources.value, ...orderedAdded];
      activeScope.value = "all";

      const merged = scanResult.value;
      if ((!hadFilesBefore || !selectedCluster.value) && merged && merged.clusters.length > 0) {
        if (workspaceMode.value === "diagnosis") {
          await prepareClusterSelection(merged.clusters[0]);
        } else {
          selectedCluster.value = merged.clusters[0];
        }
      }

      const hints: string[] = [];
      if (skippedDup > 0) hints.push(`跳过 ${skippedDup} 个重复切片`);
      if (skippedEntries.length > 0) hints.push(`忽略 ${skippedEntries.length} 个非日志/异常条目`);
      if (truncatedByLimit) hints.push("已达单批 100 切片上限");
      if (truncatedWarningCount > 0) {
        hints.push(`${truncatedWarningCount} 个切片尾部截断已容错保留`);
      }
      const hintSuffix = hints.length > 0 ? `（${hints.join("，")}）` : "";

      if (hadFilesBefore) {
        showToast(
          `已追加 ${orderedAdded.length} 个日志切片，当前共 ${logSources.value.length} 个${hintSuffix}`
        );
      } else if (orderedAdded.length > 1) {
        showToast(`已流式导入 ${orderedAdded.length} 个日志切片并自动排序合并${hintSuffix}`);
      } else if (hintSuffix) {
        showToast(`已导入 ${orderedAdded[0].fileName}${hintSuffix}`);
      }
    }

    if (failedNames.length > 0) {
      showToast(`部分日志解析失败：${failedNames[0]}`);
    }
  } finally {
    scanning.value = false;
    scanningLabel.value = null;
    scanProgress.value = null;
  }
}

function handleSelectScope(scope: string) {
  if (scope === activeScope.value) return;
  activeScope.value = scope;
  triageMarkdown.value = "";
  triageError.value = null;
  softSummaryData.value = null;
  softSummaryMarkdown.value = "";
  softSummaryError.value = null;
  softSummarySourceKey.value = "";
  const merged = scanResult.value;
  if (!merged || merged.clusters.length === 0) {
    selectedCluster.value = null;
    preparedContext.value = null;
    return;
  }
  const stillExists =
    selectedCluster.value &&
    merged.clusters.find((c) => c.fingerprint === selectedCluster.value!.fingerprint);
  if (stillExists) {
    selectedCluster.value = stillExists;
  } else if (workspaceMode.value === "diagnosis") {
    void prepareClusterSelection(merged.clusters[0]);
  } else {
    selectedCluster.value = merged.clusters[0];
  }
}

function handleRemoveLogSource(sourceId: string) {
  const target = logSources.value.find((s) => s.id === sourceId);
  logSources.value = logSources.value.filter((s) => s.id !== sourceId);
  if (activeScope.value === sourceId) {
    activeScope.value = "all";
  }
  triageMarkdown.value = "";
  triageError.value = null;
  softSummaryData.value = null;
  softSummaryMarkdown.value = "";
  softSummaryError.value = null;
  softSummarySourceKey.value = "";
  if (logSources.value.length === 0) {
    selectedCluster.value = null;
    preparedContext.value = null;
    markdownReport.value = "";
    sqlGuard.value = null;
    followupTurns.value = [];
  } else if (scanResult.value && scanResult.value.clusters.length > 0) {
    const stillExists =
      selectedCluster.value &&
      scanResult.value.clusters.find(
        (c) => c.fingerprint === selectedCluster.value!.fingerprint
      );
    if (!stillExists) {
      selectedCluster.value = scanResult.value.clusters[0];
      if (workspaceMode.value === "diagnosis") {
        void prepareClusterSelection(scanResult.value.clusters[0]);
      }
    }
  }
  if (target) {
    showToast(`已移除 ${target.fileName}`);
  }
}

function handleRemoveLogGroup(groupId: string) {
  const removed = logSources.value.filter((s) => s.groupId === groupId);
  if (removed.length === 0) return;
  const groupName = removed[0].groupName || "归档分组";
  const removedIds = new Set(removed.map((s) => s.id));
  logSources.value = logSources.value.filter((s) => s.groupId !== groupId);
  if (
    activeScope.value === `${GROUP_SCOPE_PREFIX}${groupId}` ||
    removedIds.has(activeScope.value)
  ) {
    activeScope.value = "all";
  }
  triageMarkdown.value = "";
  triageError.value = null;
  softSummaryData.value = null;
  softSummaryMarkdown.value = "";
  softSummaryError.value = null;
  softSummarySourceKey.value = "";
  if (logSources.value.length === 0) {
    selectedCluster.value = null;
    preparedContext.value = null;
    markdownReport.value = "";
    sqlGuard.value = null;
    followupTurns.value = [];
  } else if (scanResult.value && scanResult.value.clusters.length > 0) {
    const stillExists =
      selectedCluster.value &&
      scanResult.value.clusters.find(
        (c) => c.fingerprint === selectedCluster.value!.fingerprint
      );
    if (!stillExists) {
      selectedCluster.value = scanResult.value.clusters[0];
      if (workspaceMode.value === "diagnosis") {
        void prepareClusterSelection(scanResult.value.clusters[0]);
      }
    }
  }
  showToast(`已移除 ${groupName}（共 ${removed.length} 个切片）`);
}

function handleClearAllLogSources() {
  logSources.value = [];
  activeScope.value = "all";
  selectedCluster.value = null;
  preparedContext.value = null;
  markdownReport.value = "";
  sqlGuard.value = null;
  followupTurns.value = [];
  followupLoading.value = false;
  triageMarkdown.value = "";
  triageError.value = null;
  triageAnalyzing.value = false;
  softSummaryData.value = null;
  softSummaryMarkdown.value = "";
  softSummaryError.value = null;
  softSummaryAnalyzing.value = false;
  softSummarySourceKey.value = "";
  showToast("已清空全部已导入日志");
}

async function handleParsePaste(rawText: string) {
  triageMarkdown.value = "";
  triageError.value = null;
  triageAnalyzing.value = false;
  softSummaryData.value = null;
  softSummaryMarkdown.value = "";
  softSummaryError.value = null;
  softSummaryAnalyzing.value = false;
  softSummarySourceKey.value = "";
  try {
    const res = await parsePastedLog(
      rawText,
      effectivePackagePrefix.value,
      config.value.maxClusters
    );
    const seq = nextSourceSeq++;
    const pasteEntry: LogSourceEntry = {
      id: `paste_${Date.now()}_${seq}`,
      kind: "paste",
      filePath: null,
      rawText,
      fileName: res.fileName || `粘贴日志 #${seq + 1}`,
      colorIndex: seq,
      scanResult: res,
    };
    logSources.value = [...logSources.value, pasteEntry];
    activeScope.value = logSources.value.length > 1 ? pasteEntry.id : "all";
    if (res.clusters.length > 0) {
      await handleSelectCluster(
        scanResult.value?.clusters[0] ?? res.clusters[0]
      );
    } else {
      showToast("未在粘贴内容中识别到 Java 报错堆栈，可直接切换「日志关键字检索」查询");
    }
  } catch (err) {
    showToast(`解析失败：${String(err)}`);
  }
}

async function handleLoadDemo() {
  try {
    scanning.value = true;
    scanningLabel.value = "正在准备内置演示工程与线上日志...";
    const demo = await setupDemoWorkspace();
    const demoProject: ProjectProfile = {
      id: "demo_workspace",
      name: "内置演示项目",
      projectPath: demo.projectPath,
      ddlPath: demo.ddlPath,
      packagePrefix: demo.packagePrefix,
    };
    const nextProjects = [...(config.value.projects ?? [])];
    const existingIdx = nextProjects.findIndex((p) => p.id === demoProject.id);
    if (existingIdx >= 0) {
      nextProjects[existingIdx] = demoProject;
    } else {
      nextProjects.push(demoProject);
    }
    config.value = {
      ...config.value,
      projectPath: demo.projectPath,
      ddlPath: demo.ddlPath,
      packagePrefix: demo.packagePrefix,
      projects: nextProjects,
      activeProjectId:
        config.value.activeProjectId === "auto" ? "auto" : demoProject.id,
    };
    await saveConfig(config.value);
    showToast("已生成内置演示工程、DDL 与 7.5 万行线上日志");
    await handleAppendLogFiles([demo.logFilePath]);
  } catch (err) {
    scanning.value = false;
    scanningLabel.value = null;
    showToast(`加载演示环境失败：${String(err)}`);
  }
}

async function handleDiagnoseSearchSnippet(payload: {
  snippetText: string;
  targetLine: number;
  startLine: number;
  keyword: string;
}) {
  try {
    const parsed = await parsePastedLog(
      payload.snippetText,
      effectivePackagePrefix.value,
      5
    );
    let cluster: ErrorCluster;
    if (parsed.clusters.length > 0) {
      const baseOffset = Math.max(0, payload.startLine - 1);
      const rawCluster = parsed.clusters[0];
      const mappedLines = (rawCluster.occurrenceLines ?? [])
        .map((ln) => ln + baseOffset)
        .filter((ln) => ln > 0);
      cluster = {
        ...rawCluster,
        occurrenceLines:
          mappedLines.length > 0 ? mappedLines : [payload.targetLine],
      };
    } else {
      cluster = {
        id: `search_line_${payload.targetLine}_${Date.now()}`,
        fingerprint: `KeywordSearch@${payload.keyword}:L${payload.targetLine}`,
        exceptionType: `关键字定位日志 (第 ${payload.targetLine} 行)`,
        message: `关键字「${payload.keyword}」上下文片段`,
        count: 1,
        firstSeen: `Line ${payload.targetLine}`,
        lastSeen: `Line ${payload.targetLine}`,
        sampleTraceId: null,
        businessFrame: null,
        frames: [],
        rawSample: payload.snippetText,
        occurrenceLines: [payload.targetLine],
      };
    }
    workspaceMode.value = "diagnosis";
    await handleSelectCluster(cluster);
    if (preparedContext.value) {
      await handleDiagnose();
    }
  } catch (err) {
    showToast(`送入 AI 诊断失败：${String(err)}`);
  }
}

async function prepareClusterSelection(cluster: ErrorCluster) {
  selectedCluster.value = cluster;
  preparedContext.value = null;
  markdownReport.value = "";
  sqlGuard.value = null;
  followupTurns.value = [];
  followupLoading.value = false;
  preparing.value = true;
  try {
    preparedContext.value = await prepareDiagnosisContext(
      cluster,
      config.value
    );
  } catch (err) {
    showToast(`准备诊断上下文失败：${String(err)}`);
  } finally {
    preparing.value = false;
  }
}

async function handleSelectCluster(cluster: ErrorCluster) {
  workspaceMode.value = "diagnosis";
  diagnosisPanelRef.value?.switchTab("ai");
  await prepareClusterSelection(cluster);
}

async function handleInspectClusterInSearch(cluster: ErrorCluster) {
  const needsContextSync = selectedCluster.value?.id !== cluster.id;
  workspaceMode.value = "search";
  if (needsContextSync) {
    void prepareClusterSelection(cluster);
  }
  await nextTick();
  await logSearchPanelRef.value?.inspectCluster(cluster);
}

async function handleTrackTraceIdInSearch(traceId: string) {
  const trimmed = traceId.trim();
  if (!trimmed) return;
  workspaceMode.value = "search";
  await nextTick();
  await logSearchPanelRef.value?.searchByKeyword(trimmed);
}

async function runTraceAiStream(summary: TraceTimelineSummary) {
  traceAnalyzing.value = true;
  traceMarkdown.value = "";
  traceSqlGuard.value = null;
  traceError.value = null;
  try {
    await startTraceAiAnalysis(summary, config.value, (evt) => {
      if (evt.event === "delta") {
        traceMarkdown.value += evt.data.content;
      } else if (evt.event === "done") {
        traceMarkdown.value = evt.data.fullContent;
        traceSqlGuard.value = evt.data.sqlGuard;
        traceAnalyzing.value = false;
      } else if (evt.event === "error") {
        traceError.value = evt.data.message;
        traceAnalyzing.value = false;
        showToast(`TraceId 链路分析失败：${evt.data.message}`);
      }
    });
  } catch (err) {
    traceError.value = String(err);
    traceAnalyzing.value = false;
    showToast(`调用 TraceId 链路分析失败：${String(err)}`);
  }
}

async function handleAnalyzeTrace(traceId: string) {
  const trimmed = traceId.trim();
  if (!trimmed) return;
  traceTargetId.value = trimmed;
  traceDrawerOpen.value = true;
  tracePreparing.value = true;
  traceAnalyzing.value = false;
  traceSummary.value = null;
  traceMarkdown.value = "";
  traceSqlGuard.value = null;
  traceError.value = null;

  try {
    const filePaths = scopedLogSources.value
      .map((s) => s.filePath)
      .filter((p): p is string => Boolean(p && p.trim()));
    const summary = await prepareTraceTimeline({
      filePath: filePaths.length === 1 ? filePaths[0] : null,
      filePaths: filePaths.length > 0 ? filePaths : null,
      rawText: filePaths.length === 0 ? currentRawLogText.value : null,
      traceId: trimmed,
    });
    traceSummary.value = summary;
    tracePreparing.value = false;
    await runTraceAiStream(summary);
  } catch (err) {
    tracePreparing.value = false;
    traceError.value = String(err);
    showToast(`抽取链路失败：${String(err)}`);
  }
}

async function handleReanalyzeTrace() {
  if (!traceSummary.value || traceAnalyzing.value) return;
  await runTraceAiStream(traceSummary.value);
}

async function handleJumpFromTraceToLine(payload: {
  lineNumber: number;
  filePath?: string | null;
}) {
  traceDrawerOpen.value = false;
  workspaceMode.value = "search";
  await nextTick();
  await logSearchPanelRef.value?.jumpToLineNumber(
    payload.lineNumber,
    payload.filePath ?? null
  );
}

async function runGlobalAiTriage() {
  if (!scanResult.value || scanResult.value.clusters.length === 0) return;
  triageAnalyzing.value = true;
  triageMarkdown.value = "";
  triageError.value = null;
  try {
    await startGlobalAiTriage(scanResult.value, config.value, (evt) => {
      if (evt.event === "delta") {
        triageMarkdown.value += evt.data.content;
      } else if (evt.event === "done") {
        triageMarkdown.value = evt.data.fullContent;
        triageAnalyzing.value = false;
      } else if (evt.event === "error") {
        triageError.value = evt.data.message;
        triageAnalyzing.value = false;
        showToast(`AI 全局研判失败：${evt.data.message}`);
      }
    });
  } catch (err) {
    triageError.value = String(err);
    triageAnalyzing.value = false;
    showToast(`调用 AI 全局研判失败：${String(err)}`);
  }
}

async function handleOpenGlobalTriage() {
  if (!scanResult.value || scanResult.value.clusters.length === 0) {
    showToast("请先导入日志并扫描出异常聚类后再执行全局研判");
    return;
  }
  triageDrawerOpen.value = true;
  if (!triageMarkdown.value && !triageAnalyzing.value) {
    await runGlobalAiTriage();
  }
}

async function handleSelectClusterFromTriage(cluster: ErrorCluster) {
  triageDrawerOpen.value = false;
  await handleSelectCluster(cluster);
}

async function runSoftErrorAiStream(summary: SoftErrorAnalysisSummary) {
  if (summary.groups.length === 0) {
    softSummaryAnalyzing.value = false;
    softSummaryMarkdown.value = "";
    softSummaryError.value = null;
    return;
  }
  softSummaryAnalyzing.value = true;
  softSummaryMarkdown.value = "";
  softSummaryError.value = null;
  try {
    await startSoftErrorAiSummary(summary, config.value, (evt) => {
      if (evt.event === "delta") {
        softSummaryMarkdown.value += evt.data.content;
      } else if (evt.event === "done") {
        softSummaryMarkdown.value = evt.data.fullContent;
        softSummaryAnalyzing.value = false;
      } else if (evt.event === "error") {
        softSummaryError.value = evt.data.message;
        softSummaryAnalyzing.value = false;
        showToast(`AI 业务异常归纳失败：${evt.data.message}`);
      }
    });
  } catch (err) {
    softSummaryError.value = String(err);
    softSummaryAnalyzing.value = false;
    showToast(`调用 AI 业务异常归纳失败：${String(err)}`);
  }
}

async function ensureClusterSoftSummaryPrepared(): Promise<SoftErrorAnalysisSummary | null> {
  if (!scanResult.value || scanResult.value.clusters.length === 0) {
    return null;
  }
  const cacheKey = `clusters:${activeScope.value}:${scanResult.value.totalErrorEvents}:${scanResult.value.clusters.length}`;
  if (softSummarySourceKey.value === cacheKey && softSummaryData.value) {
    return softSummaryData.value;
  }
  softSummarySourceKey.value = cacheKey;
  softSummaryPreparing.value = true;
  softSummaryAnalyzing.value = false;
  softSummaryData.value = null;
  softSummaryMarkdown.value = "";
  softSummaryError.value = null;
  try {
    const summary = await prepareSoftErrorSummaryFromClusters(scanResult.value);
    softSummaryData.value = summary;
    return summary;
  } catch (err) {
    softSummaryError.value = String(err);
    showToast(`准备软报错统计失败：${String(err)}`);
    return null;
  } finally {
    softSummaryPreparing.value = false;
  }
}

async function handleOpenSoftTabInDiagnosis() {
  await ensureClusterSoftSummaryPrepared();
}

async function handleRunSoftErrorAiFromTab() {
  if (softSummaryAnalyzing.value) return;
  const summary = await ensureClusterSoftSummaryPrepared();
  if (summary && summary.groups.length > 0) {
    await runSoftErrorAiStream(summary);
  }
}

async function handleSelectClusterFromSoftSummary(clusterId: string) {
  const found = scanResult.value?.clusters.find((c) => c.id === clusterId);
  if (!found) return;
  await handleSelectCluster(found);
}

async function handleSearchKeywordFromSoftSummary(keyword: string) {
  workspaceMode.value = "search";
  await nextTick();
  await logSearchPanelRef.value?.searchByKeyword(keyword);
}

async function handleAnalyzeTraceFromSoftSummary(traceId: string) {
  await handleAnalyzeTrace(traceId);
}

async function handleDiagnose() {
  if (!selectedCluster.value || !preparedContext.value) return;
  diagnosing.value = true;
  markdownReport.value = "";
  sqlGuard.value = null;
  followupTurns.value = [];
  followupLoading.value = false;

  try {
    await startAiDiagnosis(
      selectedCluster.value,
      preparedContext.value,
      config.value,
      (evt) => {
        if (evt.event === "delta") {
          markdownReport.value += evt.data.content;
        } else if (evt.event === "done") {
          markdownReport.value = evt.data.fullContent;
          sqlGuard.value = evt.data.sqlGuard;
          diagnosing.value = false;
        } else if (evt.event === "error") {
          diagnosing.value = false;
          showToast(`AI 诊断失败：${evt.data.message}`);
        }
      }
    );
  } catch (err) {
    diagnosing.value = false;
    showToast(`调用大模型失败：${String(err)}`);
  }
}

async function handleAskFollowup(question: string) {
  if (
    !selectedCluster.value ||
    !preparedContext.value ||
    !markdownReport.value.trim() ||
    followupLoading.value
  ) {
    return;
  }

  const history: ChatMessage[] = [
    { role: "assistant", content: markdownReport.value },
  ];
  for (const turn of followupTurns.value) {
    if (turn.question.trim() && turn.answer.trim() && !turn.error) {
      history.push({ role: "user", content: turn.question });
      history.push({ role: "assistant", content: turn.answer });
    }
  }

  const turnId = `turn_${Date.now()}_${Math.random().toString(36).slice(2, 6)}`;
  followupTurns.value.push({
    id: turnId,
    question,
    answer: "",
    sqlGuard: null,
    streaming: true,
    error: null,
  });
  const activeIdx = followupTurns.value.length - 1;
  followupLoading.value = true;

  try {
    await startDiagnosisFollowup(
      selectedCluster.value,
      preparedContext.value,
      history,
      question,
      config.value,
      (evt) => {
        const target = followupTurns.value[activeIdx];
        if (!target || target.id !== turnId) return;
        if (evt.event === "delta") {
          target.answer += evt.data.content;
        } else if (evt.event === "done") {
          target.answer = evt.data.fullContent;
          target.sqlGuard = evt.data.sqlGuard;
          target.streaming = false;
          followupLoading.value = false;
        } else if (evt.event === "error") {
          target.error = evt.data.message;
          target.streaming = false;
          followupLoading.value = false;
          showToast(`AI 追问失败：${evt.data.message}`);
        }
      }
    );
  } catch (err) {
    const target = followupTurns.value[activeIdx];
    if (target && target.id === turnId) {
      target.error = String(err);
      target.streaming = false;
    }
    followupLoading.value = false;
    showToast(`调用大模型追问失败：${String(err)}`);
  }
}

function handleClearFollowups() {
  if (followupLoading.value) return;
  followupTurns.value = [];
}

function extractReportSummary(markdown: string): string {
  const withoutCode = markdown.replace(/```[\s\S]*?```/g, " ");
  const lines = withoutCode
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0 && !line.startsWith("#"))
    .map((line) =>
      line
        .replace(/^>\s*/, "")
        .replace(/^[-*]\s+/, "")
        .replace(/\*\*(.*?)\*\*/g, "$1")
        .replace(/`([^`]+)`/g, "$1")
    );
  const plain = lines.join(" ").replace(/\s+/g, " ").trim();
  return (plain || markdown.trim()).slice(0, 320);
}

function extractReplyTemplate(markdown: string): string {
  const idx = markdown.search(/回复话术/);
  if (idx < 0) return "";
  const tail = markdown.slice(idx);
  const quoteLines = tail
    .split(/\r?\n/)
    .filter((line) => line.trim().startsWith(">"))
    .map((line) => line.trim().replace(/^>\s?/, ""));
  return quoteLines.join("\n").trim();
}

async function handleSaveCase() {
  if (!selectedCluster.value || !markdownReport.value) return;
  const completedFollowups = followupTurns.value.filter(
    (t) => t.answer.trim() && !t.streaming && !t.error
  );
  const allSafeSqls = [
    ...(sqlGuard.value?.safeSqls ?? []),
    ...completedFollowups.flatMap((t) => t.sqlGuard?.safeSqls ?? []),
  ];
  const verifySql = Array.from(new Set(allSafeSqls)).join("\n\n");
  const fullReport =
    completedFollowups.length > 0
      ? `${markdownReport.value}\n\n---\n\n## 多轮追问补充记录\n\n${completedFollowups
          .map((t, idx) => `### 追问 ${idx + 1}：${t.question}\n\n${t.answer}`)
          .join("\n\n---\n\n")}`
      : markdownReport.value;

  const newCase: DiagnosisCase = {
    id: `case_${Date.now()}`,
    createdAt: new Date().toLocaleString("zh-CN"),
    exceptionType: selectedCluster.value.exceptionType,
    fingerprint: selectedCluster.value.fingerprint,
    summary: selectedCluster.value.message,
    rootCause: extractReportSummary(markdownReport.value),
    verifySql,
    replyTemplate: extractReplyTemplate(fullReport),
    fullReport,
    sanitizedStack: preparedContext.value?.sanitized.sanitizedText ?? "",
    note: "",
  };
  cases.value = await saveCase(newCase);
  showToast("完整诊断报告已沉淀至本地案例库");
}

async function handleUpdateCase(updated: DiagnosisCase) {
  cases.value = await saveCase(updated);
  showToast("案例备注已保存");
}

async function handleDeleteCase(caseId: string) {
  cases.value = await deleteCase(caseId);
}
</script>

<template>
  <div
    class="flex h-screen flex-col bg-slate-50 text-slate-900 dark:bg-slate-950 dark:text-slate-100 transition-colors duration-150"
  >
    <!-- Top Bar (Integrated macOS Overlay & Windows Frameless Titlebar) -->
    <header
      data-tauri-drag-region
      class="flex h-11 shrink-0 select-none items-center justify-between border-b border-slate-200 dark:border-slate-800 bg-white/95 dark:bg-slate-900/90"
      :class="[isMac ? 'pl-20' : 'pl-4', isWindows ? 'pr-0' : 'pr-4']"
    >
      <div class="pointer-events-none flex items-center gap-2">
        <img
          src="/favicon.svg"
          alt="LogPilot"
          class="h-6 w-6 shrink-0 rounded-md shadow-sm"
        />
        <div class="flex items-baseline gap-2">
          <span
            class="text-sm font-bold tracking-tight text-slate-900 dark:text-white"
          >
            LogPilot
          </span>
          <span class="hidden md:inline text-[11px] text-slate-500 dark:text-slate-400">
            AI 日志排查诊断助手
          </span>
        </div>
      </div>

      <div class="flex items-center gap-2">
        <!-- Project Quick Switcher -->
        <div ref="projectMenuRef" class="relative hidden md:block">
          <button
            type="button"
            class="flex items-center gap-1.5 rounded-md border border-sky-500/30 bg-sky-50 dark:bg-sky-500/10 px-2.5 py-1 text-[11px] text-sky-700 dark:text-sky-300 transition hover:border-sky-500/50 hover:bg-sky-100/80 dark:hover:bg-sky-500/15"
            @click="toggleProjectMenu"
          >
            <FolderGit2 class="h-3 w-3 shrink-0" />
            <span class="max-w-[160px] truncate">
              项目: {{ activeProjectLabel }}
            </span>
            <ChevronDown
              v-if="(config.projects ?? []).length > 0"
              class="h-3 w-3 shrink-0 transition-transform"
              :class="projectMenuOpen ? 'rotate-180' : ''"
            />
          </button>

          <div
            v-if="projectMenuOpen"
            class="absolute right-0 top-full z-40 mt-1.5 w-72 overflow-hidden rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 shadow-2xl"
          >
            <div
              class="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/70 px-3 py-2 text-[11px] text-slate-500 dark:text-slate-400"
            >
              <span>切换源码与 DDL 匹配项目</span>
              <span class="font-mono">{{ (config.projects ?? []).length }} 个</span>
            </div>

            <div class="max-h-64 overflow-y-auto p-1">
              <button
                type="button"
                class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-2 text-left text-xs transition-colors"
                :class="
                  (config.activeProjectId || 'auto') === 'auto'
                    ? 'bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-200'
                    : 'text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
                "
                @click="handleQuickSelectProject('auto')"
              >
                <div class="min-w-0">
                  <div class="flex items-center gap-1.5 font-medium">
                    <Layers class="h-3.5 w-3.5 shrink-0 text-emerald-600 dark:text-emerald-400" />
                    <span>自动匹配全部项目（推荐）</span>
                  </div>
                  <p class="mt-0.5 truncate pl-5 text-[10px] text-slate-500">
                    跨全部已配置项目自动定位源码与表 DDL
                  </p>
                </div>
                <Check
                  v-if="(config.activeProjectId || 'auto') === 'auto'"
                  class="h-3.5 w-3.5 shrink-0 text-sky-600 dark:text-sky-400"
                />
              </button>

              <div class="my-1 border-t border-slate-200 dark:border-slate-800" />

              <button
                v-for="proj in config.projects ?? []"
                :key="proj.id"
                type="button"
                class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs transition-colors"
                :class="
                  config.activeProjectId === proj.id
                    ? 'bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-200'
                    : 'text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800'
                "
                @click="handleQuickSelectProject(proj.id)"
              >
                <div class="min-w-0">
                  <p class="truncate font-medium">{{ proj.name }}</p>
                  <p
                    class="truncate font-mono text-[10px] text-slate-500"
                    :title="proj.projectPath"
                  >
                    {{ proj.projectPath || proj.packagePrefix || "未填写路径" }}
                  </p>
                </div>
                <Check
                  v-if="config.activeProjectId === proj.id"
                  class="h-3.5 w-3.5 shrink-0 text-sky-600 dark:text-sky-400"
                />
              </button>
            </div>

            <div
              class="border-t border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/60 p-1.5"
            >
              <button
                type="button"
                class="w-full rounded-lg px-2.5 py-1.5 text-center text-[11px] text-slate-600 dark:text-slate-400 hover:bg-slate-200/70 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-200"
                @click="
                  projectMenuOpen = false;
                  openSettings('projects');
                "
              >
                管理 / 新增项目配置...
              </button>
            </div>
          </div>
        </div>

        <div ref="modelMenuRef" class="relative hidden sm:block">
          <button
            type="button"
            class="flex items-center gap-1.5 rounded-md border border-emerald-500/30 bg-emerald-50 dark:bg-emerald-500/10 px-2.5 py-1 text-[11px] text-emerald-700 dark:text-emerald-300 transition hover:border-emerald-500/50 hover:bg-emerald-100/80 dark:hover:bg-emerald-500/15"
            @click="toggleModelMenu"
          >
            <Shield class="h-3 w-3 shrink-0" />
            <span class="max-w-[180px] truncate">
              {{
                isOnlineLlmConfigured
                  ? `模型: ${config.modelName}`
                  : "离线演示模式"
              }}
            </span>
            <ChevronDown
              v-if="isOnlineLlmConfigured"
              class="h-3 w-3 shrink-0 transition-transform"
              :class="modelMenuOpen ? 'rotate-180' : ''"
            />
          </button>

          <div
            v-if="modelMenuOpen"
            class="absolute right-0 top-full z-40 mt-1.5 w-72 overflow-hidden rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 shadow-2xl"
          >
            <div
              class="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/70 px-3 py-2 text-[11px]"
            >
              <span class="text-slate-500 dark:text-slate-400">
                {{
                  quickRemoteModels.length > 0
                    ? `快捷切换模型 (${quickModelOptions.length})`
                    : "快捷切换模型（预设）"
                }}
              </span>
              <button
                type="button"
                :disabled="quickModelsLoading"
                class="flex items-center gap-1 rounded px-1.5 py-0.5 text-sky-600 dark:text-sky-300 hover:bg-slate-200/70 dark:hover:bg-slate-800 disabled:opacity-50"
                @click="fetchQuickModels"
              >
                <RefreshCw
                  class="h-3 w-3"
                  :class="quickModelsLoading ? 'animate-spin' : ''"
                />
                {{ quickModelsLoading ? "拉取中" : "拉取模型" }}
              </button>
            </div>

            <div class="border-b border-slate-200 dark:border-slate-800 p-2">
              <div
                class="flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-950 px-2.5 py-1.5"
              >
                <Search
                  class="h-3.5 w-3.5 shrink-0 text-slate-400 dark:text-slate-500"
                />
                <input
                  v-model="modelFilter"
                  type="text"
                  placeholder="搜索模型..."
                  class="w-full bg-transparent text-xs text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:outline-none"
                />
              </div>
            </div>

            <div class="max-h-60 overflow-y-auto p-1">
              <button
                v-for="item in quickModelOptions"
                :key="item"
                type="button"
                class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left font-mono text-xs transition-colors"
                :class="
                  item === config.modelName
                    ? 'bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-200'
                    : 'text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100'
                "
                @click="handleQuickSelectModel(item)"
              >
                <span class="truncate">{{ item }}</span>
                <Check
                  v-if="item === config.modelName"
                  class="h-3.5 w-3.5 shrink-0 text-sky-600 dark:text-sky-400"
                />
              </button>
              <div
                v-if="quickModelOptions.length === 0"
                class="px-3 py-4 text-center text-xs text-slate-500"
              >
                无匹配模型
              </div>
            </div>

            <div
              class="border-t border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/60 p-1.5"
            >
              <button
                type="button"
                class="w-full rounded-lg px-2.5 py-1.5 text-center text-[11px] text-slate-600 dark:text-slate-400 hover:bg-slate-200/70 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-200"
                @click="
                  modelMenuOpen = false;
                  openSettings('ai');
                "
              >
                打开完整模型与接口设置...
              </button>
            </div>
          </div>
        </div>

        <button
          class="flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-2.5 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700"
          @click="casesOpen = true"
        >
          <BookOpen class="h-3.5 w-3.5" />
          案例库 ({{ cases.length }})
        </button>

        <button
          class="relative flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-2.5 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700"
          :title="
            hasAppUpdate
              ? `发现新版本 v${updateInfo?.latestVersion}，前往「设置 → 关于」查看`
              : '设置'
          "
          @click="openSettings('general')"
        >
          <Settings class="h-3.5 w-3.5" />
          设置
          <span
            v-if="hasAppUpdate"
            class="absolute -right-1 -top-1 h-2.5 w-2.5 rounded-full bg-orange-500 ring-2 ring-white dark:ring-slate-900"
          />
        </button>

        <!-- Windows Native-Style Window Controls -->
        <div
          v-if="isWindows"
          class="ml-2 flex h-11 items-stretch border-l border-slate-200 dark:border-slate-800"
        >
          <button
            type="button"
            title="最小化"
            class="flex w-11 items-center justify-center text-slate-600 dark:text-slate-300 transition hover:bg-slate-200/80 dark:hover:bg-slate-800"
            @click="handleWindowMinimize"
          >
            <Minus class="h-3.5 w-3.5" />
          </button>
          <button
            type="button"
            :title="isMaximized ? '还原' : '最大化'"
            class="flex w-11 items-center justify-center text-slate-600 dark:text-slate-300 transition hover:bg-slate-200/80 dark:hover:bg-slate-800"
            @click="handleWindowToggleMaximize"
          >
            <Copy v-if="isMaximized" class="h-3 w-3" />
            <Square v-else class="h-3 w-3" />
          </button>
          <button
            type="button"
            title="关闭"
            class="flex w-11 items-center justify-center text-slate-600 dark:text-slate-300 transition hover:bg-rose-600 hover:text-white"
            @click="handleWindowClose"
          >
            <X class="h-4 w-4" />
          </button>
        </div>
      </div>
    </header>

    <!-- Main 2-Pane Workspace -->
    <main class="flex flex-1 overflow-hidden">
      <!-- Left Sidebar: Drop Zone + Clustered Errors -->
      <aside
        v-show="!sidebarCollapsed"
        class="flex w-96 shrink-0 flex-col gap-3 border-r border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-950 p-3.5 overflow-hidden"
      >
        <LogDropZone
          :scanning="scanning"
          :scanning-label="scanningLabel"
          :progress="scanProgress"
          :dragging="dragging"
          :has-files="logSources.length > 0"
          @pick-file="handlePickFile"
          @pick-folder="handlePickFolder"
          @parse-paste="handleParsePaste"
          @load-demo="handleLoadDemo"
        />

        <ErrorClusterList
          :scan-result="scanResult"
          :selected-id="selectedCluster?.id ?? null"
          :triage-analyzing="triageAnalyzing"
          :has-triage-report="Boolean(triageMarkdown)"
          :log-sources="logSources"
          :active-scope="activeScope"
          @select="handleSelectCluster"
          @inspect-in-search="handleInspectClusterInSearch"
          @global-triage="handleOpenGlobalTriage"
          @select-scope="handleSelectScope"
          @remove-source="handleRemoveLogSource"
          @remove-group="handleRemoveLogGroup"
          @clear-all-sources="handleClearAllLogSources"
        />
      </aside>

      <!-- Right Workspace: Diagnosis Panel & Log Keyword Search -->
      <section
        class="flex flex-1 min-w-0 flex-col overflow-hidden bg-slate-50 dark:bg-slate-950/60"
      >
        <!-- Workspace Mode Switch Bar -->
        <div
          class="flex shrink-0 items-center justify-between gap-2 border-b border-slate-200 dark:border-slate-800 bg-white/90 dark:bg-slate-900/80 px-4 py-1.5"
        >
          <div class="flex items-center gap-2">
            <button
              type="button"
              :title="
                sidebarCollapsed
                  ? `展开左侧栏 (${isMac ? '⌘B' : 'Ctrl+B'})`
                  : `收起左侧栏 (${isMac ? '⌘B' : 'Ctrl+B'})`
              "
              class="flex items-center gap-1 rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-100/90 dark:bg-slate-950 px-2 py-1.5 text-xs text-slate-600 dark:text-slate-300 transition hover:border-slate-300 hover:bg-slate-200/80 hover:text-slate-900 dark:hover:border-slate-700 dark:hover:bg-slate-800 dark:hover:text-slate-100"
              @click="toggleSidebar"
            >
              <PanelLeftOpen v-if="sidebarCollapsed" class="h-3.5 w-3.5" />
              <PanelLeftClose v-else class="h-3.5 w-3.5" />
              <span class="hidden sm:inline text-[11px]">
                {{ sidebarCollapsed ? "展开栏" : "收起栏" }}
              </span>
            </button>

            <div
              class="inline-flex rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-100 dark:bg-slate-950 p-0.5 text-xs"
            >
              <button
                type="button"
                class="flex items-center gap-1.5 rounded-md px-3 py-1 font-medium transition"
                :class="
                  workspaceMode === 'diagnosis'
                    ? 'bg-white text-sky-700 shadow-sm dark:bg-slate-800 dark:text-sky-300'
                    : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
                "
                @click="workspaceMode = 'diagnosis'"
              >
                <Sparkles class="h-3.5 w-3.5" />
                异常聚类诊断
              </button>
              <button
                type="button"
                class="flex items-center gap-1.5 rounded-md px-3 py-1 font-medium transition"
                :class="
                  workspaceMode === 'search'
                    ? 'bg-white text-sky-700 shadow-sm dark:bg-slate-800 dark:text-sky-300'
                    : 'text-slate-600 hover:text-slate-900 dark:text-slate-400 dark:hover:text-slate-200'
                "
                @click="workspaceMode = 'search'"
              >
                <FileSearch class="h-3.5 w-3.5" />
                日志关键字检索
              </button>
            </div>

            <button
              type="button"
              title="打开 JSON / SQL 格式化查看器（自动提取当前定位行或选中文本，支持手动粘贴）"
              class="flex items-center gap-1.5 rounded-lg border border-sky-300/80 dark:border-sky-500/35 bg-sky-50/90 dark:bg-sky-500/10 px-2.5 py-1.5 text-xs font-medium text-sky-700 dark:text-sky-300 transition hover:border-sky-400 hover:bg-sky-100/90 dark:hover:border-sky-400/60 dark:hover:bg-sky-500/20 whitespace-nowrap"
              @click="handleOpenPayloadViewerFromToolbar"
            >
              <Braces class="h-3.5 w-3.5 shrink-0" />
              <span>JSON / SQL 查看</span>
            </button>
          </div>

          <span
            v-if="scanResult"
            class="hidden lg:inline truncate max-w-xs font-mono text-[11px] text-slate-500"
            :title="scanResult.fileName"
          >
            {{ scanResult.fileName }} · {{ scanResult.totalLines.toLocaleString() }} 行
          </span>
        </div>

        <div class="flex-1 overflow-hidden">
          <DiagnosisPanel
            ref="diagnosisPanelRef"
            v-show="workspaceMode === 'diagnosis'"
            :cluster="selectedCluster"
            :context="preparedContext"
            :preparing="preparing"
            :diagnosing="diagnosing"
            :markdown-report="markdownReport"
            :sql-guard="sqlGuard"
            :followups="followupTurns"
            :followup-loading="followupLoading"
            :soft-error-count="softErrorClusterCount"
            :soft-preparing="softSummaryPreparing"
            :soft-analyzing="softSummaryAnalyzing"
            :soft-summary="softSummaryData"
            :soft-markdown="softSummaryMarkdown"
            :soft-error="softSummaryError"
            @diagnose="handleDiagnose"
            @save-case="handleSaveCase"
            @inspect-in-search="handleInspectClusterInSearch"
            @track-trace-id="handleTrackTraceIdInSearch"
            @ask-followup="handleAskFollowup"
            @clear-followups="handleClearFollowups"
            @open-soft-tab="handleOpenSoftTabInDiagnosis"
            @run-soft-ai="handleRunSoftErrorAiFromTab"
            @select-cluster-id="handleSelectClusterFromSoftSummary"
            @search-keyword="handleSearchKeywordFromSoftSummary"
            @analyze-trace="handleAnalyzeTraceFromSoftSummary"
          />
          <LogSearchPanel
            ref="logSearchPanelRef"
            v-show="workspaceMode === 'search'"
            :file-path="currentLogFilePath"
            :raw-text="currentRawLogText"
            :file-name="scanResult?.fileName ?? null"
            :log-sources="logSources"
            :active-scope="activeScope"
            :config="config"
            :clusters="scanResult?.clusters ?? []"
            @update:scope="handleSelectScope"
            @diagnose-snippet="handleDiagnoseSearchSnippet"
            @analyze-trace="handleAnalyzeTrace"
            @open-payload-viewer="handleOpenPayloadViewer"
            @toast="showToast"
          />
        </div>
      </section>
    </main>

    <!-- Toast -->
    <div
      v-if="toastMessage"
      class="fixed bottom-5 right-5 z-50 rounded-lg border border-sky-500/40 bg-white dark:bg-slate-900 px-4 py-2.5 text-xs text-sky-700 dark:text-sky-200 shadow-xl"
    >
      {{ toastMessage }}
    </div>

    <SettingsModal
      :open="settingsOpen"
      :config="config"
      :initial-tab="settingsInitialTab"
      :app-version="appVersion"
      :update-info="updateInfo"
      :checking-update="checkingUpdate"
      :update-error="updateError"
      @close="settingsOpen = false"
      @save="handleSaveConfig"
      @check-update="runCheckUpdates(false)"
      @toggle-auto-check-update="handleToggleAutoCheckUpdate"
    />

    <CaseDrawer
      :open="casesOpen"
      :cases="cases"
      @close="casesOpen = false"
      @update="handleUpdateCase"
      @delete="handleDeleteCase"
    />

    <TraceAnalysisDrawer
      :open="traceDrawerOpen"
      :trace-id="traceTargetId"
      :preparing="tracePreparing"
      :analyzing="traceAnalyzing"
      :summary="traceSummary"
      :markdown="traceMarkdown"
      :sql-guard="traceSqlGuard"
      :error="traceError"
      @close="traceDrawerOpen = false"
      @reanalyze="handleReanalyzeTrace"
      @jump-line="handleJumpFromTraceToLine"
    />

    <GlobalTriageDrawer
      :open="triageDrawerOpen"
      :scan-result="scanResult"
      :analyzing="triageAnalyzing"
      :markdown="triageMarkdown"
      :error="triageError"
      @close="triageDrawerOpen = false"
      @reanalyze="runGlobalAiTriage"
      @select-cluster="handleSelectClusterFromTriage"
    />

    <PayloadViewerModal
      :open="payloadViewerOpen"
      :initial-request="payloadViewerRequest"
      @close="payloadViewerOpen = false"
      @search-value="handleSearchValueFromPayload"
      @toast="showToast"
    />
  </div>
</template>
