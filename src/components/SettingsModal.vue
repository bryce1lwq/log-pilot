<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import {
  FolderOpen,
  FileCode2,
  X,
  Check,
  PlugZap,
  Loader2,
  CheckCircle2,
  AlertCircle,
  RefreshCw,
  Sun,
  Moon,
  RotateCcw,
  FileText,
  Plus,
  Trash2,
  FolderGit2,
  Layers,
  SlidersHorizontal,
  Sparkles,
  Info,
} from "lucide-vue-next";
import type {
  AppConfig,
  AppTheme,
  LlmTestResult,
  ProjectProfile,
  SettingsTab,
  UpdateCheckResult,
} from "../types";
import {
  getDefaultPrompt,
  listLlmModels,
  pickDirectory,
  pickSqlFile,
  testLlmConnection,
} from "../api/tauri";
import {
  getPresetModelsForBaseUrl,
  isLocalBaseUrl,
} from "../constants/models";
import { applyTheme, normalizeTheme } from "../utils/theme";
import ModelSelect from "./ModelSelect.vue";
import SettingsAboutTab from "./SettingsAboutTab.vue";

const props = withDefaults(
  defineProps<{
    open: boolean;
    config: AppConfig;
    initialTab?: SettingsTab;
    appVersion?: string;
    updateInfo?: UpdateCheckResult | null;
    checkingUpdate?: boolean;
    updateError?: string | null;
  }>(),
  {
    initialTab: "general",
    appVersion: "0.1.3",
    updateInfo: null,
    checkingUpdate: false,
    updateError: null,
  }
);

const emit = defineEmits<{
  (e: "close"): void;
  (e: "save", config: AppConfig): void;
  (e: "check-update"): void;
  (e: "toggle-auto-check-update", enabled: boolean): void;
}>();

const NAV_ITEMS: Array<{
  id: SettingsTab;
  label: string;
  title: string;
  description: string;
}> = [
  {
    id: "general",
    label: "通用设置",
    title: "通用设置",
    description: "配置应用外观主题与大日志异常聚合偏好",
  },
  {
    id: "projects",
    label: "项目配置",
    title: "本地 Java 项目配置",
    description: "管理本地微服务源码根目录、包名前缀与表结构 DDL 映射",
  },
  {
    id: "ai",
    label: "AI 模型与 Prompt",
    title: "AI 模型与诊断 Prompt",
    description: "配置 OpenAI 兼容大模型接口、连通性探测与自定义 System Prompt",
  },
  {
    id: "about",
    label: "关于",
    title: "关于 LogPilot",
    description: "查看当前版本、检查 GitHub Releases 更新与反馈渠道",
  },
];

function extractBasename(pathStr: string): string {
  const trimmed = pathStr.trim().replace(/[\\/]+$/, "");
  if (!trimmed) return "";
  const parts = trimmed.split(/[\\/]/);
  return parts[parts.length - 1] || "";
}

function cloneConfig(cfg: AppConfig): AppConfig {
  const projects: ProjectProfile[] = (cfg.projects ?? []).map((p) => ({ ...p }));
  if (
    projects.length === 0 &&
    (cfg.projectPath.trim() || cfg.ddlPath.trim())
  ) {
    projects.push({
      id: "project_default",
      name: extractBasename(cfg.projectPath) || "默认项目",
      projectPath: cfg.projectPath,
      ddlPath: cfg.ddlPath,
      packagePrefix: cfg.packagePrefix,
    });
  }
  return {
    ...cfg,
    theme: normalizeTheme(cfg.theme),
    customPrompt: cfg.customPrompt ?? "",
    projects,
    activeProjectId: cfg.activeProjectId || "auto",
    autoCheckUpdate: cfg.autoCheckUpdate ?? true,
  };
}

function serializeEditableFields(cfg: AppConfig): string {
  return JSON.stringify({
    theme: normalizeTheme(cfg.theme),
    maxClusters: Number(cfg.maxClusters) || 50,
    activeProjectId: cfg.activeProjectId || "auto",
    projects: (cfg.projects ?? []).map((p) => ({
      id: p.id,
      name: p.name.trim(),
      projectPath: p.projectPath.trim(),
      ddlPath: p.ddlPath.trim(),
      packagePrefix: p.packagePrefix.trim(),
    })),
    apiBaseUrl: cfg.apiBaseUrl.trim(),
    apiKey: cfg.apiKey.trim(),
    modelName: cfg.modelName.trim(),
    customPrompt: (cfg.customPrompt ?? "").trim(),
  });
}

const activeTab = ref<SettingsTab>(props.initialTab);
const form = ref<AppConfig>(cloneConfig(props.config));
const baselineSnapshot = ref<string>(serializeEditableFields(form.value));
const editingProjectId = ref<string>("");

const testing = ref(false);
const testResult = ref<LlmTestResult | null>(null);
const testError = ref<string | null>(null);

const loadingModels = ref(false);
const remoteModels = ref<string[]>([]);
const modelsError = ref<string | null>(null);
let fetchModelsSeq = 0;

const defaultPromptCache = ref<string>("");
const loadingDefaultPrompt = ref(false);
const justSaved = ref(false);
let justSavedTimer: ReturnType<typeof setTimeout> | null = null;

function clearJustSaved() {
  justSaved.value = false;
  if (justSavedTimer) {
    clearTimeout(justSavedTimer);
    justSavedTimer = null;
  }
}

onBeforeUnmount(() => {
  clearJustSaved();
});

const currentNavMeta = computed(
  () => NAV_ITEMS.find((item) => item.id === activeTab.value) ?? NAV_ITEMS[0]
);

const hasUnsavedChanges = computed(
  () => serializeEditableFields(form.value) !== baselineSnapshot.value
);

const showSaveControls = computed(
  () => activeTab.value !== "about" || hasUnsavedChanges.value
);

const hasNewVersion = computed(() =>
  Boolean(props.updateInfo?.hasUpdate && props.updateInfo?.latestVersion)
);

const editingProject = computed<ProjectProfile | null>(() => {
  if (form.value.projects.length === 0) return null;
  return (
    form.value.projects.find((p) => p.id === editingProjectId.value) ??
    form.value.projects[0]
  );
});

const availableModels = computed(() => {
  if (remoteModels.value.length > 0) {
    return remoteModels.value;
  }
  return getPresetModelsForBaseUrl(form.value.apiBaseUrl);
});

const modelSourceLabel = computed(() => {
  if (remoteModels.value.length > 0) {
    return "接口可用模型";
  }
  return "常用预设模型";
});

const hasCustomPrompt = computed(() => form.value.customPrompt.trim().length > 0);

function syncEditingSelection() {
  if (form.value.projects.length === 0) {
    editingProjectId.value = "";
    return;
  }
  if (
    form.value.activeProjectId &&
    form.value.activeProjectId !== "auto" &&
    form.value.projects.some((p) => p.id === form.value.activeProjectId)
  ) {
    editingProjectId.value = form.value.activeProjectId;
  } else if (
    !form.value.projects.some((p) => p.id === editingProjectId.value)
  ) {
    editingProjectId.value = form.value.projects[0].id;
  }
}

watch(
  () => props.config,
  (val) => {
    if (!props.open) {
      form.value = cloneConfig(val);
      baselineSnapshot.value = serializeEditableFields(form.value);
      syncEditingSelection();
    } else {
      // Keep instant-save About toggle synced without discarding unsaved edits in other tabs
      form.value.autoCheckUpdate = val.autoCheckUpdate ?? true;
    }
  },
  { deep: true }
);

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      activeTab.value = props.initialTab ?? "general";
      form.value = cloneConfig(props.config);
      baselineSnapshot.value = serializeEditableFields(form.value);
      syncEditingSelection();
      clearJustSaved();
      testResult.value = null;
      testError.value = null;
      modelsError.value = null;
      remoteModels.value = [];
      if (canAutoFetchModels()) {
        fetchRemoteModels(true);
      }
    } else {
      clearJustSaved();
      applyTheme(props.config.theme, false);
    }
  }
);

watch(hasUnsavedChanges, (dirty) => {
  if (dirty && justSaved.value) {
    clearJustSaved();
  }
});

watch(
  () => [form.value.apiBaseUrl, form.value.apiKey],
  () => {
    testResult.value = null;
    testError.value = null;
    remoteModels.value = [];
    modelsError.value = null;
  }
);

watch(
  () => form.value.modelName,
  () => {
    testResult.value = null;
    testError.value = null;
  }
);

function selectTheme(nextTheme: AppTheme) {
  form.value.theme = nextTheme;
  applyTheme(nextTheme, false);
}

function handleAddProject() {
  const idx = form.value.projects.length + 1;
  const newProj: ProjectProfile = {
    id: `proj_${Date.now()}_${idx}`,
    name: `项目 ${idx}`,
    projectPath: "",
    ddlPath: "",
    packagePrefix: form.value.packagePrefix || "com.bosssoft",
  };
  form.value.projects.push(newProj);
  editingProjectId.value = newProj.id;
}

function handleDeleteProject(projectId: string) {
  const idx = form.value.projects.findIndex((p) => p.id === projectId);
  if (idx < 0) return;
  form.value.projects.splice(idx, 1);
  if (form.value.activeProjectId === projectId) {
    form.value.activeProjectId = "auto";
  }
  syncEditingSelection();
}

async function chooseProjectDir() {
  if (!editingProject.value) return;
  const dir = await pickDirectory("选择本地 Java 工程根目录");
  if (dir) {
    editingProject.value.projectPath = dir;
    const base = extractBasename(dir);
    if (
      base &&
      (!editingProject.value.name.trim() ||
        /^项目\s*\d+$/.test(editingProject.value.name.trim()) ||
        editingProject.value.name.trim() === "默认项目")
    ) {
      editingProject.value.name = base;
    }
  }
}

async function chooseDdlFile() {
  if (!editingProject.value) return;
  const file = await pickSqlFile();
  if (file) editingProject.value.ddlPath = file;
}

function canAutoFetchModels(): boolean {
  const base = form.value.apiBaseUrl.trim();
  if (!base.startsWith("http://") && !base.startsWith("https://")) {
    return false;
  }
  return Boolean(form.value.apiKey.trim()) || isLocalBaseUrl(base);
}

async function fetchRemoteModels(silent = false) {
  const seq = ++fetchModelsSeq;
  loadingModels.value = true;
  modelsError.value = null;
  try {
    const res = await listLlmModels({
      ...form.value,
      apiBaseUrl: form.value.apiBaseUrl.trim(),
      modelName: form.value.modelName.trim(),
      apiKey: form.value.apiKey.trim(),
    });
    if (seq !== fetchModelsSeq) return;
    remoteModels.value = res.models;
  } catch (err) {
    if (seq !== fetchModelsSeq) return;
    if (!silent) {
      modelsError.value = String(err);
    }
  } finally {
    if (seq === fetchModelsSeq) {
      loadingModels.value = false;
    }
  }
}

async function handleLoadDefaultPrompt() {
  if (defaultPromptCache.value) {
    form.value.customPrompt = defaultPromptCache.value;
    return;
  }
  loadingDefaultPrompt.value = true;
  try {
    const prompt = await getDefaultPrompt();
    defaultPromptCache.value = prompt;
    form.value.customPrompt = prompt;
  } catch (err) {
    console.error("Failed to load default prompt:", err);
  } finally {
    loadingDefaultPrompt.value = false;
  }
}

function handleResetPrompt() {
  form.value.customPrompt = "";
}

const resolvedEndpointPreview = computed(() => {
  const trimmed = form.value.apiBaseUrl.trim().replace(/\/+$/, "");
  if (!trimmed) return "";
  if (trimmed.endsWith("/chat/completions")) return trimmed;
  const schemeIdx = trimmed.indexOf("://");
  const afterScheme = schemeIdx >= 0 ? trimmed.slice(schemeIdx + 3) : trimmed;
  return afterScheme.includes("/")
    ? `${trimmed}/chat/completions`
    : `${trimmed}/v1/chat/completions`;
});

function applyPreset(preset: "deepseek" | "ollama" | "openai") {
  if (preset === "deepseek") {
    form.value.apiBaseUrl = "https://api.deepseek.com/v1";
    form.value.modelName = "deepseek-chat";
  } else if (preset === "ollama") {
    form.value.apiBaseUrl = "http://localhost:11434/v1";
    form.value.modelName = "qwen2.5-coder:14b";
    form.value.apiKey = "";
    fetchRemoteModels(true);
  } else {
    form.value.apiBaseUrl = "https://api.openai.com/v1";
    form.value.modelName = "gpt-4o-mini";
  }
}

async function handleTestConnection() {
  testing.value = true;
  testResult.value = null;
  testError.value = null;
  try {
    const res = await testLlmConnection({
      ...form.value,
      apiBaseUrl: form.value.apiBaseUrl.trim(),
      modelName: form.value.modelName.trim(),
      apiKey: form.value.apiKey.trim(),
    });
    testResult.value = res;
  } catch (err) {
    testError.value = String(err);
  } finally {
    testing.value = false;
  }
}

function handleCancel() {
  applyTheme(props.config.theme, false);
  emit("close");
}

function handleSave() {
  const nextTheme = normalizeTheme(form.value.theme);
  applyTheme(nextTheme, true);

  const cleanedProjects: ProjectProfile[] = form.value.projects
    .map((p, idx) => ({
      id: p.id || `proj_${Date.now()}_${idx}`,
      name:
        p.name.trim() ||
        extractBasename(p.projectPath) ||
        `项目 ${idx + 1}`,
      projectPath: p.projectPath.trim(),
      ddlPath: p.ddlPath.trim(),
      packagePrefix: p.packagePrefix.trim(),
    }))
    .filter((p) => p.projectPath || p.ddlPath || p.packagePrefix);

  let activeId = form.value.activeProjectId || "auto";
  if (
    activeId !== "auto" &&
    !cleanedProjects.some((p) => p.id === activeId)
  ) {
    activeId = "auto";
  }

  const primaryProject =
    cleanedProjects.find((p) => p.id === activeId) ?? cleanedProjects[0];

  const clampedMaxClusters = Math.min(
    200,
    Math.max(5, Number(form.value.maxClusters) || 50)
  );

  const nextConfig: AppConfig = {
    ...form.value,
    maxClusters: clampedMaxClusters,
    projectPath: primaryProject?.projectPath ?? "",
    ddlPath: primaryProject?.ddlPath ?? "",
    packagePrefix:
      primaryProject?.packagePrefix ||
      form.value.packagePrefix.trim() ||
      "com.bosssoft",
    projects: cleanedProjects,
    activeProjectId: activeId,
    apiBaseUrl: form.value.apiBaseUrl.trim(),
    modelName: form.value.modelName.trim(),
    apiKey: form.value.apiKey.trim(),
    theme: nextTheme,
    customPrompt: form.value.customPrompt.trim(),
    autoCheckUpdate: props.config.autoCheckUpdate ?? true,
  };

  emit("save", nextConfig);
  form.value = cloneConfig(nextConfig);
  baselineSnapshot.value = serializeEditableFields(form.value);
  syncEditingSelection();

  clearJustSaved();
  justSaved.value = true;
  justSavedTimer = setTimeout(() => {
    justSaved.value = false;
    justSavedTimer = null;
  }, 2200);
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 dark:bg-black/70 backdrop-blur-sm p-4"
  >
    <div
      class="flex w-full max-w-4xl h-[min(84vh,660px)] flex-col overflow-hidden rounded-2xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 shadow-2xl"
    >
      <!-- Top Bar -->
      <div
        class="flex shrink-0 items-center justify-between border-b border-slate-200 dark:border-slate-800 px-5 py-3.5"
      >
        <div class="flex items-center gap-2.5">
          <h3 class="text-base font-semibold text-slate-900 dark:text-slate-100">
            设置
          </h3>
          <span
            class="hidden sm:inline-block text-xs text-slate-400 dark:text-slate-500"
          >
            /
          </span>
          <span
            class="hidden sm:inline-block text-xs font-medium text-slate-600 dark:text-slate-300"
          >
            {{ currentNavMeta.title }}
          </span>
        </div>
        <button
          type="button"
          title="关闭"
          class="rounded-lg p-1 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100"
          @click="handleCancel"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <!-- Two-Column Body -->
      <div class="flex min-h-0 flex-1 flex-col sm:flex-row overflow-hidden">
        <!-- Left Navigation Rail -->
        <aside
          class="flex shrink-0 sm:w-48 sm:flex-col gap-1 border-b sm:border-b-0 sm:border-r border-slate-200 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-950/60 p-2.5 overflow-x-auto sm:overflow-y-auto"
        >
          <button
            v-for="item in NAV_ITEMS"
            :key="item.id"
            type="button"
            class="flex shrink-0 items-center justify-between gap-2 rounded-lg px-3 py-2 text-xs font-medium transition text-left"
            :class="
              activeTab === item.id
                ? 'bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-200 ring-1 ring-sky-500/25'
                : 'text-slate-600 dark:text-slate-400 hover:bg-slate-200/60 dark:hover:bg-slate-800/80 hover:text-slate-900 dark:hover:text-slate-100'
            "
            @click="activeTab = item.id"
          >
            <span class="flex items-center gap-2 min-w-0">
              <SlidersHorizontal
                v-if="item.id === 'general'"
                class="h-4 w-4 shrink-0"
              />
              <FolderGit2
                v-else-if="item.id === 'projects'"
                class="h-4 w-4 shrink-0"
              />
              <Sparkles
                v-else-if="item.id === 'ai'"
                class="h-4 w-4 shrink-0"
              />
              <Info v-else class="h-4 w-4 shrink-0" />
              <span class="truncate">{{ item.label }}</span>
            </span>

            <span
              v-if="item.id === 'projects' && form.projects.length > 0"
              class="rounded-full px-1.5 py-0.5 text-[10px] leading-none"
              :class="
                activeTab === 'projects'
                  ? 'bg-sky-100 text-sky-700 dark:bg-sky-500/25 dark:text-sky-200'
                  : 'bg-slate-200/80 text-slate-600 dark:bg-slate-800 dark:text-slate-400'
              "
            >
              {{ form.projects.length }}
            </span>

            <span
              v-else-if="item.id === 'about' && hasNewVersion"
              class="h-2 w-2 shrink-0 rounded-full bg-orange-500 ring-2 ring-orange-500/25"
              :title="`发现新版本 v${updateInfo?.latestVersion}`"
            />
          </button>
        </aside>

        <!-- Right Content Panel -->
        <div class="flex min-w-0 flex-1 flex-col overflow-hidden">
          <div class="flex-1 overflow-y-auto px-5 py-4 text-sm">
            <!-- Section Header -->
            <div class="mb-4">
              <h4 class="text-sm font-semibold text-slate-900 dark:text-slate-100">
                {{ currentNavMeta.title }}
              </h4>
              <p class="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
                {{ currentNavMeta.description }}
              </p>
            </div>

            <!-- Group 1: General Settings -->
            <div v-if="activeTab === 'general'" class="space-y-4">
              <div
                class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/50 px-4 py-3.5"
              >
                <div>
                  <p class="text-xs font-semibold text-slate-800 dark:text-slate-200">
                    外观主题
                  </p>
                  <p class="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
                    点击实时预览深色 / 浅色界面风格，点击保存后持久化生效
                  </p>
                </div>
                <div
                  class="inline-flex shrink-0 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 p-0.5"
                >
                  <button
                    type="button"
                    class="flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition"
                    :class="
                      form.theme === 'light'
                        ? 'bg-sky-600 text-white shadow-sm'
                        : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                    "
                    @click="selectTheme('light')"
                  >
                    <Sun class="h-3.5 w-3.5" />
                    浅色
                  </button>
                  <button
                    type="button"
                    class="flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium transition"
                    :class="
                      form.theme === 'dark'
                        ? 'bg-sky-600 text-white shadow-sm'
                        : 'text-slate-600 dark:text-slate-400 hover:text-slate-900 dark:hover:text-slate-200'
                    "
                    @click="selectTheme('dark')"
                  >
                    <Moon class="h-3.5 w-3.5" />
                    深色
                  </button>
                </div>
              </div>

              <div
                class="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/50 px-4 py-3.5"
              >
                <div class="min-w-0 flex-1">
                  <label
                    for="settings-max-clusters"
                    class="block text-xs font-semibold text-slate-800 dark:text-slate-200"
                  >
                    最大异常聚合条数
                  </label>
                  <p class="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
                    单次扫描大日志时保留的 Top 异常聚类数量上限（范围 5 - 200）
                  </p>
                </div>
                <input
                  id="settings-max-clusters"
                  v-model.number="form.maxClusters"
                  type="number"
                  min="5"
                  max="200"
                  class="w-24 shrink-0 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 focus:border-sky-500 focus:outline-none"
                />
              </div>
            </div>

            <!-- Group 2: Multi-Project Profiles Management -->
            <div v-else-if="activeTab === 'projects'" class="space-y-3.5">
              <div
                class="rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/40 p-4 space-y-3.5"
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <div class="flex items-center gap-2">
                    <FolderGit2 class="h-4 w-4 text-sky-600 dark:text-sky-400" />
                    <span class="text-xs font-semibold text-slate-800 dark:text-slate-200">
                      已配置项目（{{ form.projects.length }} 个）
                    </span>
                  </div>
                  <div class="flex flex-wrap items-center gap-2">
                    <label
                      class="flex items-center gap-1.5 text-[11px] text-slate-600 dark:text-slate-400"
                    >
                      <Layers class="h-3.5 w-3.5 text-emerald-600 dark:text-emerald-400" />
                      匹配模式：
                      <select
                        v-model="form.activeProjectId"
                        class="rounded-md border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 px-2 py-1 text-[11px] text-slate-800 dark:text-slate-200 focus:border-sky-500 focus:outline-none"
                      >
                        <option value="auto">自动匹配全部项目（推荐）</option>
                        <option
                          v-for="p in form.projects"
                          :key="p.id"
                          :value="p.id"
                        >
                          仅使用：{{ p.name || "未命名项目" }}
                        </option>
                      </select>
                    </label>
                    <button
                      type="button"
                      class="flex items-center gap-1 rounded-lg bg-sky-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-sky-500"
                      @click="handleAddProject"
                    >
                      <Plus class="h-3.5 w-3.5" />
                      新增项目
                    </button>
                  </div>
                </div>

                <div
                  v-if="form.projects.length === 0"
                  class="rounded-lg border border-dashed border-slate-300 dark:border-slate-700 bg-white/70 dark:bg-slate-900/50 p-6 text-center text-xs text-slate-500"
                >
                  <p>
                    尚未配置本地 Java 项目。添加多个微服务项目后，系统可自动跨项目精准定位源码与表 DDL。
                  </p>
                  <button
                    type="button"
                    class="mt-3 inline-flex items-center gap-1.5 rounded-lg border border-sky-500/40 bg-sky-50 dark:bg-sky-500/10 px-3 py-1.5 text-xs font-medium text-sky-700 dark:text-sky-300 hover:bg-sky-100 dark:hover:bg-sky-500/20"
                    @click="handleAddProject"
                  >
                    <Plus class="h-3.5 w-3.5" />
                    添加第一个项目
                  </button>
                </div>

                <template v-else>
                  <!-- Project Selector Pills -->
                  <div class="flex flex-wrap gap-1.5">
                    <button
                      v-for="proj in form.projects"
                      :key="proj.id"
                      type="button"
                      class="flex items-center gap-1.5 rounded-lg border px-2.5 py-1 text-xs transition"
                      :class="
                        editingProject?.id === proj.id
                          ? 'border-sky-500 bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-200 font-medium'
                          : 'border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 text-slate-600 dark:text-slate-300 hover:border-slate-300 dark:hover:border-slate-600'
                      "
                      @click="editingProjectId = proj.id"
                    >
                      <span class="max-w-[160px] truncate">{{
                        proj.name || "未命名项目"
                      }}</span>
                      <span
                        v-if="form.activeProjectId === proj.id"
                        class="h-1.5 w-1.5 rounded-full bg-emerald-500"
                        title="当前指定项目"
                      />
                    </button>
                  </div>

                  <!-- Active Editing Project Form -->
                  <div
                    v-if="editingProject"
                    class="space-y-3.5 rounded-lg border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/90 p-4"
                  >
                    <div class="flex flex-col sm:flex-row sm:items-center justify-between gap-3">
                      <div class="flex-1">
                        <label
                          class="mb-1 block text-[11px] font-medium text-slate-600 dark:text-slate-400"
                        >
                          项目名称
                        </label>
                        <input
                          v-model="editingProject.name"
                          type="text"
                          placeholder="如：expense-model-server"
                          class="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
                        />
                      </div>
                      <div class="flex-1">
                        <label
                          class="mb-1 block text-[11px] font-medium text-slate-600 dark:text-slate-400"
                        >
                          业务包名前缀（多个用逗号分隔）
                        </label>
                        <input
                          v-model="editingProject.packagePrefix"
                          type="text"
                          placeholder="com.bosssoft,com.gov.chinatax"
                          class="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
                        />
                      </div>
                      <button
                        type="button"
                        title="删除此项目"
                        class="self-end sm:mt-5 shrink-0 rounded-lg border border-rose-500/30 p-1.5 text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-500/10"
                        @click="handleDeleteProject(editingProject.id)"
                      >
                        <Trash2 class="h-3.5 w-3.5" />
                      </button>
                    </div>

                    <div>
                      <label
                        class="mb-1 block text-[11px] font-medium text-slate-600 dark:text-slate-400"
                      >
                        本地 Java 工程根目录（仅本机读取，绝不上传整个仓库）
                      </label>
                      <div class="flex gap-2">
                        <input
                          v-model="editingProject.projectPath"
                          type="text"
                          placeholder="/Users/you/IdeaProjects/expense-service"
                          class="flex-1 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
                        />
                        <button
                          type="button"
                          class="flex shrink-0 items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-3 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700"
                          @click="chooseProjectDir"
                        >
                          <FolderOpen class="h-3.5 w-3.5" />
                          选择目录
                        </button>
                      </div>
                    </div>

                    <div>
                      <label
                        class="mb-1 block text-[11px] font-medium text-slate-600 dark:text-slate-400"
                      >
                        表结构 DDL 文件路径（schema.sql，可选）
                      </label>
                      <div class="flex gap-2">
                        <input
                          v-model="editingProject.ddlPath"
                          type="text"
                          placeholder="/path/to/schema.sql"
                          class="flex-1 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-1.5 text-xs text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
                        />
                        <button
                          type="button"
                          class="flex shrink-0 items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-3 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700"
                          @click="chooseDdlFile"
                        >
                          <FileCode2 class="h-3.5 w-3.5" />
                          选择 SQL
                        </button>
                      </div>
                    </div>
                  </div>
                </template>
              </div>
            </div>

            <!-- Group 3: AI Model & Custom System Prompt -->
            <div v-else-if="activeTab === 'ai'" class="space-y-4">
              <!-- LLM Endpoint Card -->
              <div
                class="rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/40 p-4 space-y-3"
              >
                <div class="flex flex-wrap items-center justify-between gap-2">
                  <span class="text-xs font-semibold text-slate-800 dark:text-slate-200">
                    大模型接口配置（OpenAI 兼容格式）
                  </span>
                  <div class="flex gap-1.5">
                    <button
                      type="button"
                      class="rounded bg-slate-100 dark:bg-slate-800 px-2 py-0.5 text-[11px] text-sky-600 dark:text-sky-300 hover:bg-slate-200 dark:hover:bg-slate-700"
                      @click="applyPreset('deepseek')"
                    >
                      DeepSeek
                    </button>
                    <button
                      type="button"
                      class="rounded bg-slate-100 dark:bg-slate-800 px-2 py-0.5 text-[11px] text-emerald-700 dark:text-emerald-300 hover:bg-slate-200 dark:hover:bg-slate-700"
                      @click="applyPreset('ollama')"
                    >
                      本地 Ollama
                    </button>
                    <button
                      type="button"
                      class="rounded bg-slate-100 dark:bg-slate-800 px-2 py-0.5 text-[11px] text-slate-700 dark:text-slate-300 hover:bg-slate-200 dark:hover:bg-slate-700"
                      @click="applyPreset('openai')"
                    >
                      OpenAI
                    </button>
                  </div>
                </div>

                <div class="space-y-3">
                  <div>
                    <label class="mb-1 block text-xs text-slate-600 dark:text-slate-400">
                      API Base URL（支持第三方 OpenAI 兼容中转，如 https://api.maolaoapi.cc/v1）
                    </label>
                    <input
                      v-model="form.apiBaseUrl"
                      type="text"
                      placeholder="https://api.maolaoapi.cc/v1"
                      class="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-xs text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
                    />
                    <p
                      v-if="resolvedEndpointPreview"
                      class="mt-1 truncate font-mono text-[11px] text-slate-500"
                    >
                      实际请求地址：{{ resolvedEndpointPreview }}
                    </p>
                  </div>

                  <div class="grid grid-cols-1 sm:grid-cols-2 gap-3">
                    <div>
                      <div class="mb-1 flex items-center justify-between gap-2">
                        <label class="block text-xs text-slate-600 dark:text-slate-400">
                          Model Name
                        </label>
                        <button
                          type="button"
                          :disabled="loadingModels"
                          class="flex items-center gap-1 text-[11px] text-sky-600 dark:text-sky-400 hover:text-sky-500 dark:hover:text-sky-300 disabled:opacity-50"
                          @click="fetchRemoteModels(false)"
                        >
                          <RefreshCw
                            class="h-3 w-3"
                            :class="loadingModels ? 'animate-spin' : ''"
                          />
                          {{ loadingModels ? "拉取中..." : "拉取模型" }}
                        </button>
                      </div>
                      <ModelSelect
                        v-model="form.modelName"
                        :options="availableModels"
                        :loading="loadingModels"
                        :source-label="modelSourceLabel"
                        :error-hint="modelsError"
                        placeholder="选择或输入模型名称"
                        @refresh="fetchRemoteModels(false)"
                      />
                    </div>
                    <div>
                      <label class="mb-1 block text-xs text-slate-600 dark:text-slate-400">
                        API Key（留空则自动启用离线演示模式）
                      </label>
                      <input
                        v-model="form.apiKey"
                        type="password"
                        placeholder="sk-..."
                        class="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-xs text-slate-900 dark:text-slate-100 focus:border-sky-500 focus:outline-none"
                      />
                    </div>
                  </div>

                  <div class="flex flex-wrap items-center justify-between gap-2 pt-1">
                    <button
                      type="button"
                      :disabled="testing"
                      class="flex items-center gap-1.5 rounded-lg border border-sky-500/40 bg-sky-50 dark:bg-sky-500/10 px-3 py-1.5 text-xs font-medium text-sky-700 dark:text-sky-300 hover:bg-sky-100 dark:hover:bg-sky-500/20 disabled:opacity-50"
                      @click="handleTestConnection"
                    >
                      <Loader2 v-if="testing" class="h-3.5 w-3.5 animate-spin" />
                      <PlugZap v-else class="h-3.5 w-3.5" />
                      {{ testing ? "正在测试连通..." : "测试连通" }}
                    </button>
                    <span class="text-[11px] text-slate-500">
                      使用当前输入框配置直接发起一次轻量探测，无需先保存
                    </span>
                  </div>

                  <div
                    v-if="testResult"
                    class="rounded-lg border border-emerald-500/35 bg-emerald-50 dark:bg-emerald-500/10 p-2.5 text-xs text-emerald-800 dark:text-emerald-200 select-text"
                  >
                    <div
                      class="flex items-center gap-1.5 font-medium text-emerald-700 dark:text-emerald-300"
                    >
                      <CheckCircle2 class="h-4 w-4 shrink-0" />
                      <span>{{ testResult.message }}</span>
                    </div>
                    <div
                      class="mt-1 space-y-0.5 pl-5 font-mono text-[11px] text-emerald-700/90 dark:text-emerald-200/85 break-all"
                    >
                      <div>
                        模型：{{ testResult.model }} | 回复：{{ testResult.replyPreview }}
                      </div>
                      <div>端点：{{ testResult.endpoint }}</div>
                    </div>
                  </div>

                  <div
                    v-if="testError"
                    class="rounded-lg border border-rose-500/40 bg-rose-50 dark:bg-rose-500/10 p-2.5 text-xs text-rose-800 dark:text-rose-200 select-text"
                  >
                    <div class="flex items-start gap-1.5">
                      <AlertCircle
                        class="mt-0.5 h-4 w-4 shrink-0 text-rose-500 dark:text-rose-400"
                      />
                      <div class="break-all leading-relaxed">
                        <span class="font-medium text-rose-700 dark:text-rose-300">
                          连通失败：
                        </span>
                        {{ testError }}
                      </div>
                    </div>
                  </div>
                </div>
              </div>

              <!-- Custom System Prompt Card -->
              <div
                class="rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-950/40 p-4"
              >
                <div class="mb-2 flex flex-wrap items-center justify-between gap-2">
                  <div class="flex items-center gap-2">
                    <span class="text-xs font-semibold text-slate-800 dark:text-slate-200">
                      自定义诊断 Prompt（System Prompt）
                    </span>
                    <span
                      class="rounded-full px-2 py-0.5 text-[10px] font-medium"
                      :class="
                        hasCustomPrompt
                          ? 'bg-sky-100 text-sky-700 dark:bg-sky-500/15 dark:text-sky-300'
                          : 'bg-slate-200/80 text-slate-600 dark:bg-slate-800 dark:text-slate-400'
                      "
                    >
                      {{ hasCustomPrompt ? "已自定义" : "使用内置默认" }}
                    </span>
                  </div>
                  <div class="flex items-center gap-1.5">
                    <button
                      type="button"
                      :disabled="loadingDefaultPrompt"
                      class="flex items-center gap-1 rounded bg-slate-100 dark:bg-slate-800 px-2 py-1 text-[11px] text-sky-600 dark:text-sky-300 hover:bg-slate-200 dark:hover:bg-slate-700 disabled:opacity-50"
                      @click="handleLoadDefaultPrompt"
                    >
                      <FileText class="h-3 w-3" />
                      载入默认模板
                    </button>
                    <button
                      v-if="hasCustomPrompt"
                      type="button"
                      class="flex items-center gap-1 rounded bg-slate-100 dark:bg-slate-800 px-2 py-1 text-[11px] text-slate-600 dark:text-slate-300 hover:bg-slate-200 dark:hover:bg-slate-700"
                      @click="handleResetPrompt"
                    >
                      <RotateCcw class="h-3 w-3" />
                      恢复默认
                    </button>
                  </div>
                </div>

                <textarea
                  v-model="form.customPrompt"
                  rows="6"
                  placeholder="留空则使用内置默认 Prompt。可自定义角色设定、输出章节格式、数据库方言（如 Oracle/PostgreSQL）或回复话术风格；点击右上角「载入默认模板」可在默认 Prompt 基础上直接修改。"
                  class="w-full resize-y rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 p-2.5 text-xs leading-relaxed text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
                />
                <p class="mt-1.5 text-[11px] text-slate-500">
                  诊断时系统仍会自动注入脱敏报错堆栈、命中的本地 Java 源码、关联表 DDL 与历史案例。
                </p>
              </div>
            </div>

            <!-- Group 4: About -->
            <SettingsAboutTab
              v-else
              :app-version="appVersion"
              :auto-check-update="config.autoCheckUpdate ?? true"
              :update-info="updateInfo"
              :checking-update="checkingUpdate"
              :update-error="updateError"
              @check-update="emit('check-update')"
              @toggle-auto-check-update="emit('toggle-auto-check-update', $event)"
            />
          </div>

          <!-- Smart Footer Bar -->
          <div
            class="flex shrink-0 items-center justify-between gap-3 border-t border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/60 px-5 py-3"
          >
            <div class="min-w-0 text-[11px] text-slate-500 dark:text-slate-400">
              <span
                v-if="hasUnsavedChanges"
                class="inline-flex items-center gap-1.5 font-medium text-amber-600 dark:text-amber-400"
              >
                <span class="h-1.5 w-1.5 rounded-full bg-amber-500" />
                有未保存的配置修改
              </span>
              <span
                v-else-if="justSaved"
                class="inline-flex items-center gap-1.5 font-medium text-emerald-600 dark:text-emerald-400"
              >
                <CheckCircle2 class="h-3.5 w-3.5" />
                配置已保存，可继续修改其他设置
              </span>
              <span v-else-if="activeTab === 'about'">
                「启动时自动检查更新」开关切换后立即生效
              </span>
            </div>

            <div class="flex shrink-0 items-center gap-2">
              <template v-if="showSaveControls">
                <button
                  type="button"
                  class="rounded-lg border border-slate-300 dark:border-slate-700 px-4 py-1.5 text-xs text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
                  @click="handleCancel"
                >
                  {{ hasUnsavedChanges ? "取消" : "关闭" }}
                </button>
                <button
                  type="button"
                  class="flex items-center gap-1.5 rounded-lg px-4 py-1.5 text-xs font-medium text-white transition"
                  :class="
                    justSaved && !hasUnsavedChanges
                      ? 'bg-emerald-600 hover:bg-emerald-500'
                      : 'bg-sky-600 hover:bg-sky-500'
                  "
                  @click="handleSave"
                >
                  <Check class="h-3.5 w-3.5" />
                  {{ justSaved && !hasUnsavedChanges ? "已保存" : "保存配置" }}
                </button>
              </template>
              <button
                v-else
                type="button"
                class="rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-900 px-4 py-1.5 text-xs font-medium text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800"
                @click="handleCancel"
              >
                关闭
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
