<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  Settings,
  BookOpen,
  Terminal,
  Shield,
  ChevronDown,
  RefreshCw,
  Check,
  Search,
  Minus,
  Square,
  Copy,
  X,
} from "lucide-vue-next";
import LogDropZone from "./components/LogDropZone.vue";
import ErrorClusterList from "./components/ErrorClusterList.vue";
import DiagnosisPanel from "./components/DiagnosisPanel.vue";
import SettingsModal from "./components/SettingsModal.vue";
import CaseDrawer from "./components/CaseDrawer.vue";
import {
  deleteCase,
  listCases,
  listLlmModels,
  loadConfig,
  parsePastedLog,
  pickLogFile,
  prepareDiagnosisContext,
  saveCase,
  saveConfig,
  scanLogFile,
  setupDemoWorkspace,
  startAiDiagnosis,
} from "./api/tauri";
import {
  getPresetModelsForBaseUrl,
  isLocalBaseUrl,
} from "./constants/models";
import { applyTheme, getInitialTheme, normalizeTheme } from "./utils/theme";
import type {
  AppConfig,
  DiagnosisCase,
  ErrorCluster,
  LogScanResult,
  PreparedContext,
  ScanProgressEvent,
  SqlGuardReport,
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
const casesOpen = ref(false);
const cases = ref<DiagnosisCase[]>([]);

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

const dragging = ref(false);
const scanning = ref(false);
const scanProgress = ref<ScanProgressEvent | null>(null);
const scanResult = ref<LogScanResult | null>(null);

const selectedCluster = ref<ErrorCluster | null>(null);
const preparedContext = ref<PreparedContext | null>(null);
const preparing = ref(false);
const diagnosing = ref(false);
const markdownReport = ref("");
const sqlGuard = ref<SqlGuardReport | null>(null);
const toastMessage = ref<string | null>(null);

let unlistenDragDrop: (() => void) | null = null;

function showToast(msg: string) {
  toastMessage.value = msg;
  setTimeout(() => {
    if (toastMessage.value === msg) toastMessage.value = null;
  }, 3500);
}

function handleDocMouseDown(e: MouseEvent) {
  if (!modelMenuOpen.value) return;
  if (modelMenuRef.value && !modelMenuRef.value.contains(e.target as Node)) {
    modelMenuOpen.value = false;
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
    settingsOpen.value = true;
    return;
  }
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
  try {
    const loaded = await loadConfig();
    config.value = {
      ...loaded,
      theme: normalizeTheme(loaded.theme),
      customPrompt: loaded.customPrompt ?? "",
    };
    applyTheme(config.value.theme, true);
    cases.value = await listCases();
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
          handleScanFile(paths[0]);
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
  if (unlistenDragDrop) unlistenDragDrop();
  if (unlistenResize) unlistenResize();
});

async function handleSaveConfig(next: AppConfig) {
  const prev = config.value;
  const contextChanged =
    prev.projectPath !== next.projectPath ||
    prev.ddlPath !== next.ddlPath ||
    prev.packagePrefix !== next.packagePrefix;
  const endpointChanged =
    prev.apiBaseUrl !== next.apiBaseUrl || prev.apiKey !== next.apiKey;

  config.value = {
    ...next,
    theme: normalizeTheme(next.theme),
    customPrompt: next.customPrompt ?? "",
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
  const path = await pickLogFile();
  if (path) {
    await handleScanFile(path);
  }
}

async function handleScanFile(filePath: string) {
  scanning.value = true;
  scanProgress.value = null;
  selectedCluster.value = null;
  preparedContext.value = null;
  markdownReport.value = "";
  sqlGuard.value = null;

  try {
    const res = await scanLogFile(
      filePath,
      config.value.packagePrefix,
      config.value.maxClusters,
      (evt) => {
        scanProgress.value = evt;
      }
    );
    scanResult.value = res;
    if (res.clusters.length > 0) {
      await handleSelectCluster(res.clusters[0]);
    }
  } catch (err) {
    showToast(`日志解析失败：${String(err)}`);
  } finally {
    scanning.value = false;
  }
}

async function handleParsePaste(rawText: string) {
  try {
    const res = await parsePastedLog(
      rawText,
      config.value.packagePrefix,
      config.value.maxClusters
    );
    scanResult.value = res;
    if (res.clusters.length > 0) {
      await handleSelectCluster(res.clusters[0]);
    } else {
      showToast("未在粘贴内容中识别到 Java 报错堆栈");
    }
  } catch (err) {
    showToast(`解析失败：${String(err)}`);
  }
}

async function handleLoadDemo() {
  try {
    scanning.value = true;
    const demo = await setupDemoWorkspace();
    config.value = {
      ...config.value,
      projectPath: demo.projectPath,
      ddlPath: demo.ddlPath,
      packagePrefix: demo.packagePrefix,
    };
    await saveConfig(config.value);
    showToast("已生成内置演示工程、DDL 与 7.5 万行线上日志");
    await handleScanFile(demo.logFilePath);
  } catch (err) {
    scanning.value = false;
    showToast(`加载演示环境失败：${String(err)}`);
  }
}

async function handleSelectCluster(cluster: ErrorCluster) {
  selectedCluster.value = cluster;
  preparedContext.value = null;
  markdownReport.value = "";
  sqlGuard.value = null;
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

async function handleDiagnose() {
  if (!selectedCluster.value || !preparedContext.value) return;
  diagnosing.value = true;
  markdownReport.value = "";
  sqlGuard.value = null;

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

async function handleSaveCase() {
  if (!selectedCluster.value || !markdownReport.value) return;
  const verifySql = sqlGuard.value?.safeSqls.join("\n\n") ?? "";
  const newCase: DiagnosisCase = {
    id: `case_${Date.now()}`,
    createdAt: new Date().toLocaleString("zh-CN"),
    exceptionType: selectedCluster.value.exceptionType,
    fingerprint: selectedCluster.value.fingerprint,
    summary: selectedCluster.value.message,
    rootCause: markdownReport.value.slice(0, 320),
    verifySql,
    replyTemplate: "",
  };
  cases.value = await saveCase(newCase);
  showToast("排障经验已沉淀至本地案例库");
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
        <div
          class="flex h-6 w-6 items-center justify-center rounded-md bg-gradient-to-br from-sky-500 to-indigo-600 text-white shadow-sm"
        >
          <Terminal class="h-3.5 w-3.5" />
        </div>
        <div class="flex items-baseline gap-2">
          <span
            class="text-sm font-bold tracking-tight text-slate-900 dark:text-white"
          >
            LogPilot
          </span>
          <span class="hidden md:inline text-[11px] text-slate-500 dark:text-slate-400">
            AI 日志报错诊断助手
          </span>
        </div>
      </div>

      <div class="flex items-center gap-2">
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
                  settingsOpen = true;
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
          class="flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-2.5 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700"
          @click="settingsOpen = true"
        >
          <Settings class="h-3.5 w-3.5" />
          设置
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
        class="flex w-96 shrink-0 flex-col gap-3 border-r border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-950 p-3.5 overflow-hidden"
      >
        <LogDropZone
          :scanning="scanning"
          :progress="scanProgress"
          :dragging="dragging"
          @pick-file="handlePickFile"
          @parse-paste="handleParsePaste"
          @load-demo="handleLoadDemo"
        />

        <ErrorClusterList
          :scan-result="scanResult"
          :selected-id="selectedCluster?.id ?? null"
          @select="handleSelectCluster"
        />
      </aside>

      <!-- Right Workspace: Diagnosis Panel -->
      <section class="flex-1 overflow-hidden bg-slate-50 dark:bg-slate-950/60">
        <DiagnosisPanel
          :cluster="selectedCluster"
          :context="preparedContext"
          :preparing="preparing"
          :diagnosing="diagnosing"
          :markdown-report="markdownReport"
          :sql-guard="sqlGuard"
          @diagnose="handleDiagnose"
          @save-case="handleSaveCase"
        />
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
      @close="settingsOpen = false"
      @save="handleSaveConfig"
    />

    <CaseDrawer
      :open="casesOpen"
      :cases="cases"
      @close="casesOpen = false"
      @delete="handleDeleteCase"
    />
  </div>
</template>
