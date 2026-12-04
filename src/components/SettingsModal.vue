<script setup lang="ts">
import { computed, ref, watch } from "vue";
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
} from "lucide-vue-next";
import type { AppConfig, AppTheme, LlmTestResult } from "../types";
import {
  getDefaultPrompt,
  listLlmModels,
  pickDirectory,
  pickSqlFile,
  testLlmConnection,
} from "../api/tauri";
import { getPresetModelsForBaseUrl } from "../constants/models";
import { applyTheme, normalizeTheme } from "../utils/theme";
import ModelSelect from "./ModelSelect.vue";

const props = defineProps<{
  open: boolean;
  config: AppConfig;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "save", config: AppConfig): void;
}>();

const form = ref<AppConfig>({
  ...props.config,
  theme: normalizeTheme(props.config.theme),
  customPrompt: props.config.customPrompt ?? "",
});
const testing = ref(false);
const testResult = ref<LlmTestResult | null>(null);
const testError = ref<string | null>(null);

const loadingModels = ref(false);
const remoteModels = ref<string[]>([]);
const modelsError = ref<string | null>(null);
let fetchModelsSeq = 0;

const defaultPromptCache = ref<string>("");
const loadingDefaultPrompt = ref(false);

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

watch(
  () => props.config,
  (val) => {
    form.value = {
      ...val,
      theme: normalizeTheme(val.theme),
      customPrompt: val.customPrompt ?? "",
    };
  },
  { deep: true }
);

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      form.value = {
        ...props.config,
        theme: normalizeTheme(props.config.theme),
        customPrompt: props.config.customPrompt ?? "",
      };
      testResult.value = null;
      testError.value = null;
      modelsError.value = null;
      remoteModels.value = [];
    } else {
      // Revert live theme preview if user closed without saving
      applyTheme(props.config.theme, false);
    }
  }
);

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

async function fetchRemoteModels() {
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
    modelsError.value = String(err);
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

async function chooseProjectDir() {
  const dir = await pickDirectory("选择本地 Java 工程根目录");
  if (dir) form.value.projectPath = dir;
}

async function chooseDdlFile() {
  const file = await pickSqlFile();
  if (file) form.value.ddlPath = file;
}

function applyPreset(preset: "deepseek" | "ollama" | "openai") {
  if (preset === "deepseek") {
    form.value.apiBaseUrl = "https://api.deepseek.com/v1";
    form.value.modelName = "deepseek-chat";
  } else if (preset === "ollama") {
    form.value.apiBaseUrl = "http://localhost:11434/v1";
    form.value.modelName = "qwen2.5-coder:14b";
    form.value.apiKey = "";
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
  emit("save", {
    ...form.value,
    apiBaseUrl: form.value.apiBaseUrl.trim(),
    modelName: form.value.modelName.trim(),
    apiKey: form.value.apiKey.trim(),
    theme: nextTheme,
    customPrompt: form.value.customPrompt.trim(),
  });
  emit("close");
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex items-center justify-center bg-slate-950/50 dark:bg-black/70 backdrop-blur-sm p-4"
  >
    <div
      class="w-full max-w-xl rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 shadow-2xl overflow-hidden"
    >
      <div
        class="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 px-5 py-3.5"
      >
        <h3 class="text-base font-semibold text-slate-900 dark:text-slate-100">
          本地工程与大模型配置
        </h3>
        <button
          class="rounded-lg p-1 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100"
          @click="handleCancel"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="space-y-4 p-5 max-h-[76vh] overflow-y-auto text-sm">
        <!-- Theme Switcher -->
        <div
          class="flex items-center justify-between gap-3 rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/60 px-3.5 py-2.5"
        >
          <div>
            <p class="text-xs font-semibold text-slate-800 dark:text-slate-200">
              外观主题
            </p>
            <p class="mt-0.5 text-[11px] text-slate-500 dark:text-slate-400">
              切换界面深色 / 浅色风格，点击即可实时预览
            </p>
          </div>
          <div
            class="inline-flex shrink-0 rounded-lg border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 p-0.5"
          >
            <button
              type="button"
              class="flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition"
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
              class="flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition"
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

        <div>
          <label
            class="mb-1.5 block text-xs font-medium text-slate-700 dark:text-slate-300"
          >
            本地 Java 工程根目录（仅本机读取，绝不上传整个仓库）
          </label>
          <div class="flex gap-2">
            <input
              v-model="form.projectPath"
              type="text"
              placeholder="/Users/you/IdeaProjects/expense-service"
              class="flex-1 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
            />
            <button
              class="flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-3 py-2 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700"
              @click="chooseProjectDir"
            >
              <FolderOpen class="h-3.5 w-3.5" />
              选择目录
            </button>
          </div>
        </div>

        <div>
          <label
            class="mb-1.5 block text-xs font-medium text-slate-700 dark:text-slate-300"
          >
            表结构 DDL 文件路径（schema.sql，用于自动匹配关联表字段）
          </label>
          <div class="flex gap-2">
            <input
              v-model="form.ddlPath"
              type="text"
              placeholder="/path/to/schema.sql"
              class="flex-1 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
            />
            <button
              class="flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-3 py-2 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700"
              @click="chooseDdlFile"
            >
              <FileCode2 class="h-3.5 w-3.5" />
              选择 SQL
            </button>
          </div>
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <label
              class="mb-1.5 block text-xs font-medium text-slate-700 dark:text-slate-300"
            >
              业务包名前缀（用于过滤框架堆栈）
            </label>
            <input
              v-model="form.packagePrefix"
              type="text"
              placeholder="com.bosssoft"
              class="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-slate-900 dark:text-slate-100 focus:border-sky-500 focus:outline-none"
            />
          </div>
          <div>
            <label
              class="mb-1.5 block text-xs font-medium text-slate-700 dark:text-slate-300"
            >
              最大异常聚合条数
            </label>
            <input
              v-model.number="form.maxClusters"
              type="number"
              min="5"
              max="200"
              class="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-slate-900 dark:text-slate-100 focus:border-sky-500 focus:outline-none"
            />
          </div>
        </div>

        <div class="border-t border-slate-200 dark:border-slate-800 pt-4">
          <div class="mb-2 flex items-center justify-between">
            <span class="text-xs font-semibold text-slate-700 dark:text-slate-300"
              >大模型接口配置（OpenAI 兼容格式）</span
            >
            <div class="flex gap-1.5">
              <button
                class="rounded bg-slate-100 dark:bg-slate-800 px-2 py-0.5 text-[11px] text-sky-600 dark:text-sky-300 hover:bg-slate-200 dark:hover:bg-slate-700"
                @click="applyPreset('deepseek')"
              >
                DeepSeek
              </button>
              <button
                class="rounded bg-slate-100 dark:bg-slate-800 px-2 py-0.5 text-[11px] text-emerald-700 dark:text-emerald-300 hover:bg-slate-200 dark:hover:bg-slate-700"
                @click="applyPreset('ollama')"
              >
                本地 Ollama
              </button>
              <button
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
                class="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
              />
              <p
                v-if="resolvedEndpointPreview"
                class="mt-1 truncate font-mono text-[11px] text-slate-500"
              >
                实际请求地址：{{ resolvedEndpointPreview }}
              </p>
            </div>
            <div class="grid grid-cols-2 gap-3">
              <div>
                <div class="mb-1 flex items-center justify-between gap-2">
                  <label class="block text-xs text-slate-600 dark:text-slate-400"
                    >Model Name</label
                  >
                  <button
                    type="button"
                    :disabled="loadingModels"
                    class="flex items-center gap-1 text-[11px] text-sky-600 dark:text-sky-400 hover:text-sky-500 dark:hover:text-sky-300 disabled:opacity-50"
                    @click="fetchRemoteModels"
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
                  @refresh="fetchRemoteModels"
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
                  class="w-full rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 px-3 py-2 text-slate-900 dark:text-slate-100 focus:border-sky-500 focus:outline-none"
                />
              </div>
            </div>

            <div class="flex items-center justify-between gap-2 pt-1">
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
                <div>模型：{{ testResult.model }} | 回复：{{ testResult.replyPreview }}</div>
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
                  <span class="font-medium text-rose-700 dark:text-rose-300"
                    >连通失败：</span
                  >{{ testError }}
                </div>
              </div>
            </div>
          </div>
        </div>

        <!-- Custom System Prompt -->
        <div class="border-t border-slate-200 dark:border-slate-800 pt-4">
          <div class="mb-1.5 flex items-center justify-between gap-2">
            <div class="flex items-center gap-2">
              <span class="text-xs font-semibold text-slate-700 dark:text-slate-300">
                自定义诊断 Prompt（System Prompt）
              </span>
              <span
                class="rounded-full px-2 py-0.5 text-[10px] font-medium"
                :class="
                  hasCustomPrompt
                    ? 'bg-sky-100 text-sky-700 dark:bg-sky-500/15 dark:text-sky-300'
                    : 'bg-slate-100 text-slate-600 dark:bg-slate-800 dark:text-slate-400'
                "
              >
                {{ hasCustomPrompt ? "已自定义" : "使用内置默认" }}
              </span>
            </div>
            <div class="flex items-center gap-1.5">
              <button
                type="button"
                :disabled="loadingDefaultPrompt"
                class="flex items-center gap-1 rounded bg-slate-100 dark:bg-slate-800 px-2 py-0.5 text-[11px] text-sky-600 dark:text-sky-300 hover:bg-slate-200 dark:hover:bg-slate-700 disabled:opacity-50"
                @click="handleLoadDefaultPrompt"
              >
                <FileText class="h-3 w-3" />
                载入默认模板
              </button>
              <button
                v-if="hasCustomPrompt"
                type="button"
                class="flex items-center gap-1 rounded bg-slate-100 dark:bg-slate-800 px-2 py-0.5 text-[11px] text-slate-600 dark:text-slate-300 hover:bg-slate-200 dark:hover:bg-slate-700"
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
          <p class="mt-1 text-[11px] text-slate-500">
            诊断时系统仍会自动注入脱敏报错堆栈、命中的本地 Java 源码、关联表 DDL 与历史案例。
          </p>
        </div>
      </div>

      <div
        class="flex items-center justify-end gap-2 border-t border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/60 px-5 py-3"
      >
        <button
          class="rounded-lg border border-slate-300 dark:border-slate-700 px-4 py-1.5 text-xs text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
          @click="handleCancel"
        >
          取消
        </button>
        <button
          class="flex items-center gap-1.5 rounded-lg bg-sky-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-sky-500"
          @click="handleSave"
        >
          <Check class="h-3.5 w-3.5" />
          保存配置
        </button>
      </div>
    </div>
  </div>
</template>
