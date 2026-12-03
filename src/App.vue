<script setup lang="ts">
import { onMounted, onUnmounted, ref } from "vue";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { Settings, BookOpen, Terminal, Shield } from "lucide-vue-next";
import LogDropZone from "./components/LogDropZone.vue";
import ErrorClusterList from "./components/ErrorClusterList.vue";
import DiagnosisPanel from "./components/DiagnosisPanel.vue";
import SettingsModal from "./components/SettingsModal.vue";
import CaseDrawer from "./components/CaseDrawer.vue";
import {
  deleteCase,
  listCases,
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
});

const settingsOpen = ref(false);
const casesOpen = ref(false);
const cases = ref<DiagnosisCase[]>([]);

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

onMounted(async () => {
  try {
    config.value = await loadConfig();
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
});

onUnmounted(() => {
  if (unlistenDragDrop) unlistenDragDrop();
});

async function handleSaveConfig(next: AppConfig) {
  config.value = next;
  await saveConfig(next);
  showToast("配置已保存至本机");
  if (selectedCluster.value) {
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
  <div class="flex h-screen flex-col bg-slate-950 text-slate-100">
    <!-- Top Bar -->
    <header
      class="flex h-12 shrink-0 items-center justify-between border-b border-slate-800 bg-slate-900/90 px-4"
    >
      <div class="flex items-center gap-2.5">
        <div
          class="flex h-7 w-7 items-center justify-center rounded-lg bg-gradient-to-br from-sky-500 to-indigo-600 text-white shadow"
        >
          <Terminal class="h-4 w-4" />
        </div>
        <div class="flex items-baseline gap-2">
          <span class="text-sm font-bold tracking-tight text-white">
            LogPilot
          </span>
          <span class="text-[11px] text-slate-400">
            Java 线上报错智能诊断助手 · Rust + Tauri v2
          </span>
        </div>
      </div>

      <div class="flex items-center gap-2">
        <span
          class="hidden sm:flex items-center gap-1 rounded-md border border-emerald-500/25 bg-emerald-500/10 px-2 py-1 text-[11px] text-emerald-300"
        >
          <Shield class="h-3 w-3" />
          {{
            config.apiKey || config.apiBaseUrl.includes("localhost")
              ? `模型: ${config.modelName}`
              : "离线演示模式"
          }}
        </span>

        <button
          class="flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1.5 text-xs text-slate-200 hover:bg-slate-700"
          @click="casesOpen = true"
        >
          <BookOpen class="h-3.5 w-3.5" />
          案例库 ({{ cases.length }})
        </button>

        <button
          class="flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-2.5 py-1.5 text-xs text-slate-200 hover:bg-slate-700"
          @click="settingsOpen = true"
        >
          <Settings class="h-3.5 w-3.5" />
          设置
        </button>
      </div>
    </header>

    <!-- Main 2-Pane Workspace -->
    <main class="flex flex-1 overflow-hidden">
      <!-- Left Sidebar: Drop Zone + Clustered Errors -->
      <aside
        class="flex w-96 shrink-0 flex-col gap-3 border-r border-slate-800 bg-slate-950 p-3.5 overflow-hidden"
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
      <section class="flex-1 overflow-hidden bg-slate-950/60">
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
      class="fixed bottom-5 right-5 z-50 rounded-lg border border-sky-500/40 bg-slate-900 px-4 py-2.5 text-xs text-sky-200 shadow-xl"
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
