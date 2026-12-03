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
} from "lucide-vue-next";
import type { AppConfig, LlmTestResult } from "../types";
import { pickDirectory, pickSqlFile, testLlmConnection } from "../api/tauri";

const props = defineProps<{
  open: boolean;
  config: AppConfig;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "save", config: AppConfig): void;
}>();

const form = ref<AppConfig>({ ...props.config });
const testing = ref(false);
const testResult = ref<LlmTestResult | null>(null);
const testError = ref<string | null>(null);

watch(
  () => props.config,
  (val) => {
    form.value = { ...val };
  },
  { deep: true }
);

watch(
  () => props.open,
  (isOpen) => {
    if (isOpen) {
      form.value = { ...props.config };
      testResult.value = null;
      testError.value = null;
    }
  }
);

watch(
  () => [form.value.apiBaseUrl, form.value.modelName, form.value.apiKey],
  () => {
    testResult.value = null;
    testError.value = null;
  }
);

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

function handleSave() {
  emit("save", {
    ...form.value,
    apiBaseUrl: form.value.apiBaseUrl.trim(),
    modelName: form.value.modelName.trim(),
    apiKey: form.value.apiKey.trim(),
  });
  emit("close");
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/70 backdrop-blur-sm p-4"
  >
    <div
      class="w-full max-w-xl rounded-xl border border-slate-700 bg-slate-900 shadow-2xl overflow-hidden"
    >
      <div
        class="flex items-center justify-between border-b border-slate-800 px-5 py-3.5"
      >
        <h3 class="text-base font-semibold text-slate-100">
          本地工程与大模型配置
        </h3>
        <button
          class="rounded-lg p-1 text-slate-400 hover:bg-slate-800 hover:text-slate-100"
          @click="emit('close')"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="space-y-4 p-5 max-h-[75vh] overflow-y-auto text-sm">
        <div>
          <label class="mb-1.5 block text-xs font-medium text-slate-300">
            本地 Java 工程根目录（仅本机读取，绝不上传整个仓库）
          </label>
          <div class="flex gap-2">
            <input
              v-model="form.projectPath"
              type="text"
              placeholder="/Users/you/IdeaProjects/expense-service"
              class="flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-slate-100 placeholder-slate-500 focus:border-sky-500 focus:outline-none"
            />
            <button
              class="flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3 py-2 text-xs text-slate-200 hover:bg-slate-700"
              @click="chooseProjectDir"
            >
              <FolderOpen class="h-3.5 w-3.5" />
              选择目录
            </button>
          </div>
        </div>

        <div>
          <label class="mb-1.5 block text-xs font-medium text-slate-300">
            表结构 DDL 文件路径（schema.sql，用于自动匹配关联表字段）
          </label>
          <div class="flex gap-2">
            <input
              v-model="form.ddlPath"
              type="text"
              placeholder="/path/to/schema.sql"
              class="flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-slate-100 placeholder-slate-500 focus:border-sky-500 focus:outline-none"
            />
            <button
              class="flex items-center gap-1.5 rounded-lg border border-slate-700 bg-slate-800 px-3 py-2 text-xs text-slate-200 hover:bg-slate-700"
              @click="chooseDdlFile"
            >
              <FileCode2 class="h-3.5 w-3.5" />
              选择 SQL
            </button>
          </div>
        </div>

        <div class="grid grid-cols-2 gap-3">
          <div>
            <label class="mb-1.5 block text-xs font-medium text-slate-300">
              业务包名前缀（用于过滤框架堆栈）
            </label>
            <input
              v-model="form.packagePrefix"
              type="text"
              placeholder="com.bosssoft"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-slate-100 focus:border-sky-500 focus:outline-none"
            />
          </div>
          <div>
            <label class="mb-1.5 block text-xs font-medium text-slate-300">
              最大异常聚合条数
            </label>
            <input
              v-model.number="form.maxClusters"
              type="number"
              min="5"
              max="200"
              class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-slate-100 focus:border-sky-500 focus:outline-none"
            />
          </div>
        </div>

        <div class="border-t border-slate-800 pt-4">
          <div class="mb-2 flex items-center justify-between">
            <span class="text-xs font-semibold text-slate-300"
              >大模型接口配置（OpenAI 兼容格式）</span
            >
            <div class="flex gap-1.5">
              <button
                class="rounded bg-slate-800 px-2 py-0.5 text-[11px] text-sky-300 hover:bg-slate-700"
                @click="applyPreset('deepseek')"
              >
                DeepSeek
              </button>
              <button
                class="rounded bg-slate-800 px-2 py-0.5 text-[11px] text-emerald-300 hover:bg-slate-700"
                @click="applyPreset('ollama')"
              >
                本地 Ollama
              </button>
              <button
                class="rounded bg-slate-800 px-2 py-0.5 text-[11px] text-slate-300 hover:bg-slate-700"
                @click="applyPreset('openai')"
              >
                OpenAI
              </button>
            </div>
          </div>

          <div class="space-y-3">
            <div>
              <label class="mb-1 block text-xs text-slate-400">
                API Base URL（支持第三方 OpenAI 兼容中转，如 https://api.maolaoapi.cc/v1）
              </label>
              <input
                v-model="form.apiBaseUrl"
                type="text"
                placeholder="https://api.maolaoapi.cc/v1"
                class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-slate-100 placeholder-slate-500 focus:border-sky-500 focus:outline-none"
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
                <label class="mb-1 block text-xs text-slate-400">Model Name</label>
                <input
                  v-model="form.modelName"
                  type="text"
                  placeholder="gpt-5.4-mini"
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-slate-100 placeholder-slate-500 focus:border-sky-500 focus:outline-none"
                />
              </div>
              <div>
                <label class="mb-1 block text-xs text-slate-400">
                  API Key（留空则自动启用离线演示模式）
                </label>
                <input
                  v-model="form.apiKey"
                  type="password"
                  placeholder="sk-..."
                  class="w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-slate-100 focus:border-sky-500 focus:outline-none"
                />
              </div>
            </div>

            <div class="flex items-center justify-between gap-2 pt-1">
              <button
                type="button"
                :disabled="testing"
                class="flex items-center gap-1.5 rounded-lg border border-sky-500/40 bg-sky-500/10 px-3 py-1.5 text-xs font-medium text-sky-300 hover:bg-sky-500/20 disabled:opacity-50"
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
              class="rounded-lg border border-emerald-500/35 bg-emerald-500/10 p-2.5 text-xs text-emerald-200 select-text"
            >
              <div class="flex items-center gap-1.5 font-medium text-emerald-300">
                <CheckCircle2 class="h-4 w-4 shrink-0" />
                <span>{{ testResult.message }}</span>
              </div>
              <div class="mt-1 space-y-0.5 pl-5 font-mono text-[11px] text-emerald-200/85 break-all">
                <div>模型：{{ testResult.model }} | 回复：{{ testResult.replyPreview }}</div>
                <div>端点：{{ testResult.endpoint }}</div>
              </div>
            </div>

            <div
              v-if="testError"
              class="rounded-lg border border-rose-500/40 bg-rose-500/10 p-2.5 text-xs text-rose-200 select-text"
            >
              <div class="flex items-start gap-1.5">
                <AlertCircle class="mt-0.5 h-4 w-4 shrink-0 text-rose-400" />
                <div class="break-all leading-relaxed">
                  <span class="font-medium text-rose-300">连通失败：</span>{{ testError }}
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <div
        class="flex items-center justify-end gap-2 border-t border-slate-800 bg-slate-950/60 px-5 py-3"
      >
        <button
          class="rounded-lg border border-slate-700 px-4 py-1.5 text-xs text-slate-300 hover:bg-slate-800"
          @click="emit('close')"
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
