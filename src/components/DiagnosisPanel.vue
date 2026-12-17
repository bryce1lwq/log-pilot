<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { marked } from "marked";
import {
  ShieldCheck,
  ShieldAlert,
  Code2,
  Database,
  Sparkles,
  Copy,
  Check,
  BookmarkPlus,
  Loader2,
  Eye,
  EyeOff,
  FolderGit2,
  ArrowUpRight,
  GitBranch,
  Send,
  MessageSquarePlus,
  Trash2,
  FileDiff,
  MessageCircle,
  FlaskConical,
  Layers,
  Share2,
  RefreshCw,
} from "lucide-vue-next";
import SoftErrorSummaryBody from "./SoftErrorSummaryBody.vue";
import type {
  DiagnosisFollowupTurn,
  ErrorCluster,
  PreparedContext,
  SoftErrorAnalysisSummary,
  SqlGuardReport,
} from "../types";

const QUICK_FOLLOWUPS = [
  {
    key: "diff",
    label: "生成修复 Diff",
    icon: "diff",
    prompt:
      "请基于已定位的本地 Java 源码和关联 Mapper XML，给出最小侵入的防御性修复代码 Diff（使用 ```diff 代码块），并说明需要重点回归验证的边界条件。",
  },
  {
    key: "sql",
    label: "深化只读 SQL",
    icon: "sql",
    prompt:
      "请基于当前关联表 DDL，补充更精准的只读排查 SQL（仅限 SELECT），帮助统计受影响数据范围及核查异常脏数据。",
  },
  {
    key: "reply",
    label: "改写客户/现场话术",
    icon: "reply",
    prompt:
      "请把本次问题的原因与临时处理方案改写为两个版本的话术：1）给客户/业务方的温和通俗版；2）给现场实施/交付群的高效协同版，方便直接复制发送。",
  },
  {
    key: "test",
    label: "补充单元测试",
    icon: "test",
    prompt:
      "请针对出错的业务方法与空值/异常边界，补充一份 JUnit 单元测试骨架，覆盖触发本次报错的核心场景。",
  },
] as const;

const props = defineProps<{
  cluster: ErrorCluster | null;
  context: PreparedContext | null;
  preparing: boolean;
  diagnosing: boolean;
  markdownReport: string;
  sqlGuard: SqlGuardReport | null;
  followups: DiagnosisFollowupTurn[];
  followupLoading: boolean;
  softErrorCount?: number;
  softPreparing?: boolean;
  softAnalyzing?: boolean;
  softSummary?: SoftErrorAnalysisSummary | null;
  softMarkdown?: string;
  softError?: string | null;
}>();

const emit = defineEmits<{
  (e: "diagnose"): void;
  (e: "save-case"): void;
  (e: "inspect-in-search", cluster: ErrorCluster): void;
  (e: "track-trace-id", traceId: string): void;
  (e: "ask-followup", question: string): void;
  (e: "clear-followups"): void;
  (e: "open-soft-tab"): void;
  (e: "run-soft-ai"): void;
  (e: "select-cluster-id", clusterId: string): void;
  (e: "search-keyword", keyword: string): void;
  (e: "analyze-trace", traceId: string): void;
}>();

type DiagnosisTab = "ai" | "soft" | "code" | "ddl" | "stack";
const activeTab = ref<DiagnosisTab>("ai");
const showSanitizedDetail = ref(false);
const copiedSqlKey = ref<string | null>(null);
const copiedJson = ref(false);
const copiedSoftBrief = ref(false);
const copiedSoftFull = ref(false);
const copiedTurnId = ref<string | null>(null);
const savedHint = ref(false);
const followupInput = ref("");
const bodyScrollRef = ref<HTMLElement | null>(null);

function switchTab(tab: DiagnosisTab) {
  activeTab.value = tab;
  if (tab === "soft") {
    emit("open-soft-tab");
  }
}

defineExpose({
  switchTab,
});

const extractedSoftBrief = computed(() => {
  const md = props.softMarkdown ?? "";
  if (!md) return "";
  const idx = md.search(/业务软报错排查简报|业务异常归纳简报|排查简报/);
  const section = idx >= 0 ? md.slice(idx) : md;
  const quoteLines = section
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.startsWith(">"))
    .map((line) => line.replace(/^>\s?/, ""));
  const joined = quoteLines.join("\n").trim();
  return joined || md.trim();
});

async function copySoftBrief() {
  if (!extractedSoftBrief.value) return;
  await navigator.clipboard.writeText(extractedSoftBrief.value);
  copiedSoftBrief.value = true;
  setTimeout(() => {
    copiedSoftBrief.value = false;
  }, 1500);
}

async function copySoftFull() {
  if (!props.softMarkdown) return;
  await navigator.clipboard.writeText(props.softMarkdown);
  copiedSoftFull.value = true;
  setTimeout(() => {
    copiedSoftFull.value = false;
  }, 1500);
}

const isSoftCluster = computed(() => {
  const c = props.cluster;
  if (!c) return false;
  return (
    c.clusterKind === "soft_biz_error" ||
    c.clusterKind === "app_error" ||
    c.exceptionType === "ApplicationErrorLog"
  );
});

const formattedSanitizedJson = computed<string | null>(() => {
  const raw = props.context?.sanitized.sanitizedText;
  if (!raw || !raw.includes("{")) return null;
  let i = 0;
  while (i < raw.length) {
    const start = raw.indexOf("{", i);
    if (start < 0) break;
    let depth = 0;
    let inString = false;
    let escaped = false;
    let end = -1;
    for (let j = start; j < raw.length && j - start < 16000; j++) {
      const ch = raw[j];
      if (inString) {
        if (escaped) escaped = false;
        else if (ch === "\\") escaped = true;
        else if (ch === '"') inString = false;
        continue;
      }
      if (ch === '"') inString = true;
      else if (ch === "{") depth += 1;
      else if (ch === "}") {
        depth -= 1;
        if (depth === 0) {
          end = j;
          break;
        }
      }
    }
    if (end > start) {
      const candidate = raw.slice(start, end + 1);
      try {
        const parsed = JSON.parse(candidate);
        if (parsed && typeof parsed === "object") {
          return JSON.stringify(parsed, null, 2);
        }
      } catch {
        // try next object
      }
      i = end + 1;
    } else {
      i = start + 1;
    }
  }
  return null;
});

async function copyFormattedJson() {
  if (!formattedSanitizedJson.value) return;
  await navigator.clipboard.writeText(formattedSanitizedJson.value);
  copiedJson.value = true;
  setTimeout(() => {
    copiedJson.value = false;
  }, 1500);
}

const canFollowup = computed(
  () =>
    Boolean(props.cluster) &&
    Boolean(props.context) &&
    Boolean(props.markdownReport.trim()) &&
    !props.diagnosing &&
    !props.preparing
);

const renderedHtml = computed(() => {
  if (!props.markdownReport) return "";
  return marked.parse(props.markdownReport, { async: false }) as string;
});

function renderMarkdown(md: string): string {
  if (!md) return "";
  return marked.parse(md, { async: false }) as string;
}

async function copySql(text: string, key: string) {
  await navigator.clipboard.writeText(text);
  copiedSqlKey.value = key;
  setTimeout(() => {
    if (copiedSqlKey.value === key) {
      copiedSqlKey.value = null;
    }
  }, 1500);
}

async function copyTurnAnswer(text: string, id: string) {
  await navigator.clipboard.writeText(text);
  copiedTurnId.value = id;
  setTimeout(() => {
    if (copiedTurnId.value === id) {
      copiedTurnId.value = null;
    }
  }, 1500);
}

function handleSaveCase() {
  emit("save-case");
  savedHint.value = true;
  setTimeout(() => {
    savedHint.value = false;
  }, 2000);
}

function submitFollowup(raw?: string) {
  if (!canFollowup.value || props.followupLoading) return;
  const question = (raw ?? followupInput.value).trim();
  if (!question) return;
  if (raw === undefined) {
    followupInput.value = "";
  }
  activeTab.value = "ai";
  emit("ask-followup", question);
}

function handleFollowupKeydown(e: KeyboardEvent) {
  if (e.key === "Enter" && !e.shiftKey) {
    e.preventDefault();
    submitFollowup();
  }
}

watch(
  () => [activeTab.value, props.softSummary, props.softPreparing] as const,
  ([tab, summary, prep]) => {
    if (tab === "soft" && !summary && !prep && props.cluster) {
      emit("open-soft-tab");
    }
  }
);

watch(
  () => props.followups.length,
  async (nextLen, prevLen) => {
    if (nextLen > prevLen && activeTab.value === "ai") {
      await nextTick();
      const el = bodyScrollRef.value;
      if (el) {
        el.scrollTo({ top: el.scrollHeight, behavior: "smooth" });
      }
    }
  }
);
</script>

<template>
  <div class="flex h-full flex-col overflow-hidden">
    <div
      v-if="!cluster"
      class="flex h-full flex-col items-center justify-center text-center text-slate-500"
    >
      <Sparkles class="mb-3 h-10 w-10 text-slate-300 dark:text-slate-700" />
      <p class="text-sm font-medium text-slate-700 dark:text-slate-300">
        在左侧选择一条异常聚类，开始智能诊断
      </p>
      <p class="mt-1.5 max-w-md text-xs text-slate-500">
        LogPilot 将自动完成本地敏感信息脱敏、定位 Java 工程出错源码、匹配关联表
        DDL，并流式输出根因与只读核查 SQL。
      </p>
    </div>

    <template v-else>
      <!-- Top Summary Header -->
      <div
        class="border-b border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/70 px-5 py-3.5 shrink-0"
      >
        <div class="flex items-start justify-between gap-4">
          <div class="min-w-0">
            <div class="flex flex-wrap items-center gap-2">
              <span
                v-if="isSoftCluster"
                class="shrink-0 rounded-md border border-amber-400/50 bg-amber-100/90 dark:border-amber-500/35 dark:bg-amber-500/20 px-2 py-0.5 text-[11px] font-semibold text-amber-800 dark:text-amber-300"
              >
                {{ cluster.clusterKind === "soft_biz_error" ? "业务软报错" : "非堆栈报错" }}
              </span>
              <span
                v-if="cluster.bizCode"
                class="shrink-0 rounded-md border border-orange-300/70 bg-orange-50 dark:border-orange-500/35 dark:bg-orange-500/15 px-2 py-0.5 font-mono text-[11px] font-semibold text-orange-700 dark:text-orange-300"
              >
                code: {{ cluster.bizCode }}
              </span>
              <h2 class="truncate text-sm font-bold text-slate-900 dark:text-slate-100">
                {{
                  isSoftCluster && cluster.bizMsg
                    ? cluster.bizMsg
                    : cluster.exceptionType
                }}
              </h2>
              <button
                type="button"
                :title="`在日志关键字检索中查看全部 ${cluster.count} 次报错及上下文`"
                class="group inline-flex shrink-0 items-center gap-1 rounded-full border px-2.5 py-0.5 font-mono text-[11px] font-semibold transition"
                :class="
                  isSoftCluster
                    ? 'border-amber-300/90 dark:border-amber-500/35 bg-amber-100 dark:bg-amber-500/20 text-amber-800 dark:text-amber-300 hover:border-amber-500 hover:bg-amber-200 dark:hover:border-amber-400/70 dark:hover:bg-amber-500/35'
                    : 'border-rose-200/80 dark:border-rose-500/30 bg-rose-100 dark:bg-rose-500/20 text-rose-700 dark:text-rose-300 hover:border-rose-400 hover:bg-rose-200 dark:hover:border-rose-400/70 dark:hover:bg-rose-500/35'
                "
                @click="emit('inspect-in-search', cluster)"
              >
                <span>出现 {{ cluster.count }} 次</span>
                <ArrowUpRight
                  class="h-3 w-3 opacity-75 transition-transform group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:opacity-100"
                />
              </button>
              <span
                v-if="isSoftCluster && cluster.sourceLocation"
                class="shrink-0 rounded border border-sky-300/60 dark:border-sky-500/35 bg-sky-50 dark:bg-sky-500/10 px-2 py-0.5 font-mono text-[11px] text-sky-700 dark:text-sky-300"
              >
                {{ cluster.sourceLocation }}
              </span>
              <button
                v-if="cluster.sampleTraceId"
                type="button"
                :title="`在日志关键字检索中按 TraceId 追踪完整链路：${cluster.sampleTraceId}`"
                class="group inline-flex shrink-0 items-center gap-1 rounded border border-slate-200 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-2 py-0.5 font-mono text-[11px] text-slate-700 dark:text-slate-300 transition hover:border-violet-400 hover:bg-violet-50 hover:text-violet-700 dark:hover:border-violet-500/60 dark:hover:bg-violet-500/15 dark:hover:text-violet-300"
                @click="emit('track-trace-id', cluster.sampleTraceId)"
              >
                <GitBranch class="h-3 w-3 shrink-0 opacity-75 group-hover:opacity-100" />
                <span>TraceId: {{ cluster.sampleTraceId }}</span>
                <ArrowUpRight
                  class="h-3 w-3 opacity-65 transition-transform group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:opacity-100"
                />
              </button>
            </div>
            <p class="mt-1 truncate text-xs text-slate-500 dark:text-slate-400">
              {{ cluster.message || cluster.fingerprint }}
            </p>
          </div>

          <div class="flex shrink-0 items-center gap-2">
            <template v-if="activeTab === 'soft'">
              <button
                v-if="softMarkdown && !softAnalyzing"
                type="button"
                title="一键复制《业务软报错排查简报》发群或写日报"
                class="flex items-center gap-1.5 rounded-lg border border-amber-500/40 bg-amber-50 dark:bg-amber-500/15 px-3 py-1.5 text-xs font-medium text-amber-800 dark:text-amber-300 hover:bg-amber-100 dark:hover:bg-amber-500/25"
                @click="copySoftBrief"
              >
                <Check v-if="copiedSoftBrief" class="h-3.5 w-3.5 text-emerald-500" />
                <Share2 v-else class="h-3.5 w-3.5" />
                {{ copiedSoftBrief ? "已复制简报" : "复制发群简报" }}
              </button>
              <button
                v-if="softMarkdown && !softAnalyzing"
                type="button"
                class="flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-3 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700"
                @click="copySoftFull"
              >
                <Check v-if="copiedSoftFull" class="h-3.5 w-3.5 text-emerald-500" />
                <Copy v-else class="h-3.5 w-3.5" />
                {{ copiedSoftFull ? "已复制" : "复制全文" }}
              </button>
              <button
                type="button"
                :disabled="
                  softPreparing ||
                  softAnalyzing ||
                  !(softSummary && softSummary.groups.length > 0)
                "
                class="flex items-center gap-1.5 rounded-lg bg-amber-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-amber-500 disabled:opacity-50"
                @click="emit('run-soft-ai')"
              >
                <Loader2 v-if="softAnalyzing" class="h-3.5 w-3.5 animate-spin" />
                <RefreshCw v-else-if="softMarkdown" class="h-3.5 w-3.5" />
                <Layers v-else class="h-3.5 w-3.5" />
                {{
                  softAnalyzing
                    ? "AI 归纳中..."
                    : softMarkdown
                      ? "重新 AI 归纳"
                      : "开始 AI 业务归纳"
                }}
              </button>
            </template>
            <template v-else>
              <button
                v-if="markdownReport && !diagnosing"
                class="flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-3 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700"
                @click="handleSaveCase"
              >
                <Check v-if="savedHint" class="h-3.5 w-3.5 text-emerald-500 dark:text-emerald-400" />
                <BookmarkPlus v-else class="h-3.5 w-3.5" />
                {{ savedHint ? "已沉淀至案例库" : "沉淀案例" }}
              </button>
              <button
                :disabled="preparing || diagnosing"
                class="flex items-center gap-1.5 rounded-lg bg-sky-600 px-4 py-1.5 text-xs font-semibold text-white hover:bg-sky-500 disabled:opacity-50"
                @click="
                  activeTab = 'ai';
                  emit('diagnose');
                "
              >
                <Loader2 v-if="diagnosing" class="h-3.5 w-3.5 animate-spin" />
                <Sparkles v-else class="h-3.5 w-3.5" />
                {{
                  diagnosing
                    ? "AI 诊断中..."
                    : isSoftCluster
                      ? "开始 AI 单类诊断"
                      : "开始 AI 堆栈诊断"
                }}
              </button>
            </template>
          </div>
        </div>

        <!-- Context & Security Badges -->
        <div
          v-if="context"
          class="mt-3 flex flex-wrap items-center gap-2 text-[11px]"
        >
          <span
            class="flex items-center gap-1 rounded-md border border-emerald-500/30 bg-emerald-50 dark:bg-emerald-500/10 px-2 py-0.5 text-emerald-700 dark:text-emerald-300"
          >
            <ShieldCheck class="h-3.5 w-3.5" />
            本地已脱敏 {{ context.sanitized.totalHits }} 处敏感信息
          </span>
          <span
            v-for="hit in context.sanitized.hits"
            :key="hit.ruleName"
            class="rounded bg-slate-100 dark:bg-slate-800 px-1.5 py-0.5 text-slate-700 dark:text-slate-300"
          >
            {{ hit.ruleName }} ×{{ hit.count }}
          </span>
          <span
            class="flex items-center gap-1 rounded-md border border-sky-500/30 bg-sky-50 dark:bg-sky-500/10 px-2 py-0.5 text-sky-700 dark:text-sky-300"
          >
            <Code2 class="h-3.5 w-3.5" />
            命中源码 {{ context.codeSnippets.length }} 处
          </span>
          <span
            class="flex items-center gap-1 rounded-md border border-violet-500/30 bg-violet-50 dark:bg-violet-500/10 px-2 py-0.5 text-violet-700 dark:text-violet-300"
          >
            <Database class="h-3.5 w-3.5" />
            匹配表 DDL {{ context.ddlMatches.length }} 张
          </span>
          <span
            v-if="context.matchedProjects && context.matchedProjects.length > 0"
            class="flex items-center gap-1 rounded-md border border-indigo-500/30 bg-indigo-50 dark:bg-indigo-500/10 px-2 py-0.5 text-indigo-700 dark:text-indigo-300"
          >
            <FolderGit2 class="h-3.5 w-3.5" />
            命中项目：{{ context.matchedProjects.join("、") }}
          </span>
        </div>
      </div>

      <!-- Tabs -->
      <div
        class="flex items-center gap-1 overflow-x-auto border-b border-slate-200 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-950/60 px-5 pt-2 text-xs shrink-0"
      >
        <button
          type="button"
          title="针对当前选中的异常堆栈与定位源码进行 AI 根因诊断"
          class="inline-flex shrink-0 items-center gap-1.5 border-b-2 px-3 py-2 font-medium transition"
          :class="
            activeTab === 'ai'
              ? 'border-sky-500 text-sky-600 dark:border-sky-400 dark:text-sky-300'
              : 'border-transparent text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200'
          "
          @click="switchTab('ai')"
        >
          <Sparkles class="h-3.5 w-3.5" />
          AI 堆栈异常诊断
        </button>
        <button
          type="button"
          title="汇总非堆栈类软报错与业务失败码分布，AI 归纳根因与单据线索"
          class="inline-flex shrink-0 items-center gap-1.5 border-b-2 px-3 py-2 font-medium transition"
          :class="
            activeTab === 'soft'
              ? 'border-amber-500 text-amber-700 dark:border-amber-400 dark:text-amber-300'
              : 'border-transparent text-slate-500 hover:text-amber-700 dark:text-slate-400 dark:hover:text-amber-300'
          "
          @click="switchTab('soft')"
        >
          <Layers class="h-3.5 w-3.5 text-amber-500 dark:text-amber-400" />
          <span>AI 业务异常归纳（软报错）</span>
          <span
            v-if="(softErrorCount ?? 0) > 0"
            class="rounded-full bg-amber-100 dark:bg-amber-500/20 px-1.5 py-0.2 font-mono text-[10px] font-semibold text-amber-800 dark:text-amber-300"
          >
            {{ softErrorCount }}
          </span>
        </button>
        <button
          type="button"
          class="shrink-0 border-b-2 px-3 py-2 font-medium transition"
          :class="
            activeTab === 'code'
              ? 'border-sky-500 text-sky-600 dark:border-sky-400 dark:text-sky-300'
              : 'border-transparent text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200'
          "
          @click="switchTab('code')"
        >
          定位源码 ({{ context?.codeSnippets.length ?? 0 }})
        </button>
        <button
          type="button"
          class="shrink-0 border-b-2 px-3 py-2 font-medium transition"
          :class="
            activeTab === 'ddl'
              ? 'border-sky-500 text-sky-600 dark:border-sky-400 dark:text-sky-300'
              : 'border-transparent text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200'
          "
          @click="switchTab('ddl')"
        >
          关联表 DDL ({{ context?.ddlMatches.length ?? 0 }})
        </button>
        <button
          type="button"
          class="shrink-0 border-b-2 px-3 py-2 font-medium transition"
          :class="
            activeTab === 'stack'
              ? 'border-sky-500 text-sky-600 dark:border-sky-400 dark:text-sky-300'
              : 'border-transparent text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200'
          "
          @click="switchTab('stack')"
        >
          {{ isSoftCluster ? "脱敏日志与载荷" : "脱敏堆栈对比" }}
        </button>
      </div>

      <!-- Body -->
      <div ref="bodyScrollRef" class="flex-1 overflow-y-auto p-5">
        <!-- Tab: Soft Error AI Summary (independent of single-cluster preparing state) -->
        <SoftErrorSummaryBody
          v-if="activeTab === 'soft'"
          :preparing="Boolean(softPreparing)"
          :analyzing="Boolean(softAnalyzing)"
          :summary="softSummary ?? null"
          :markdown="softMarkdown ?? ''"
          :error="softError ?? null"
          :show-start-prompt="true"
          @start-ai="emit('run-soft-ai')"
          @select-cluster-id="
            activeTab = 'ai';
            emit('select-cluster-id', $event);
          "
          @search-keyword="emit('search-keyword', $event)"
          @analyze-trace="emit('analyze-trace', $event)"
        />

        <div
          v-else-if="preparing"
          class="flex items-center justify-center py-16 text-xs text-slate-500 dark:text-slate-400"
        >
          <Loader2 class="mr-2 h-4 w-4 animate-spin text-sky-500 dark:text-sky-400" />
          Rust 正在本地定位 Java 源码并匹配关联表结构...
        </div>

        <!-- Tab: AI Report -->
        <div v-else-if="activeTab === 'ai'" class="space-y-4">
          <div
            v-if="sqlGuard && sqlGuard.totalSqlBlocks > 0"
            class="rounded-xl border p-3.5"
            :class="
              sqlGuard.allReadOnly
                ? 'border-emerald-500/35 bg-emerald-50 dark:bg-emerald-500/10'
                : 'border-amber-500/40 bg-amber-50 dark:bg-amber-500/10'
            "
          >
            <div class="flex items-center justify-between">
              <div class="flex items-center gap-2 text-xs font-semibold">
                <ShieldCheck
                  v-if="sqlGuard.allReadOnly"
                  class="h-4 w-4 text-emerald-600 dark:text-emerald-400"
                />
                <ShieldAlert v-else class="h-4 w-4 text-amber-600 dark:text-amber-400" />
                <span
                  :class="
                    sqlGuard.allReadOnly
                      ? 'text-emerald-700 dark:text-emerald-300'
                      : 'text-amber-700 dark:text-amber-300'
                  "
                >
                  {{
                    sqlGuard.allReadOnly
                      ? `SQL 安全护栏已通过：共提取 ${sqlGuard.safeSqls.length} 条只读 SELECT 核查语句`
                      : `安全护栏拦截了 ${sqlGuard.blockedStatements.length} 条非只读 SQL，请人工复核`
                  }}
                </span>
              </div>
            </div>

            <div
              v-if="sqlGuard.safeSqls.length > 0"
              class="mt-2.5 flex flex-wrap gap-2"
            >
              <button
                v-for="(sql, idx) in sqlGuard.safeSqls"
                :key="idx"
                class="flex items-center gap-1.5 rounded-lg border border-emerald-500/30 bg-white dark:bg-slate-950/70 px-2.5 py-1 text-[11px] text-emerald-700 dark:text-emerald-200 hover:bg-emerald-50 dark:hover:bg-slate-900"
                @click="copySql(sql, `main-${idx}`)"
              >
                <Check
                  v-if="copiedSqlKey === `main-${idx}`"
                  class="h-3 w-3 text-emerald-600 dark:text-emerald-400"
                />
                <Copy v-else class="h-3 w-3" />
                {{
                  copiedSqlKey === `main-${idx}`
                    ? "已复制 SQL"
                    : `一键复制核查 SQL #${idx + 1}`
                }}
              </button>
            </div>
          </div>

          <div
            v-if="!markdownReport && !diagnosing"
            class="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/50 p-8 text-center"
          >
            <p class="text-sm font-medium text-slate-800 dark:text-slate-200">
              上下文已就绪（源码 + DDL + 脱敏堆栈）
            </p>
            <p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
              点击右上角「开始 AI 诊断」，流式生成根因分析、只读核查 SQL
              与现场回复话术。
            </p>
          </div>

          <template v-else>
            <div
              class="markdown-body rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/50 p-5"
              v-html="renderedHtml"
            />

            <!-- Multi-turn Follow-up Conversation -->
            <div v-if="canFollowup || followups.length > 0" class="space-y-3 pt-1">
              <div class="flex items-center justify-between">
                <div class="flex items-center gap-1.5 text-xs font-semibold text-slate-700 dark:text-slate-300">
                  <MessageSquarePlus class="h-3.5 w-3.5 text-sky-500" />
                  <span>继续追问 AI（已携带脱敏堆栈、源码、DDL 与本轮诊断结论）</span>
                </div>
                <button
                  v-if="followups.length > 0 && !followupLoading"
                  type="button"
                  class="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[11px] text-slate-500 hover:bg-slate-200/70 hover:text-rose-600 dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-rose-400"
                  @click="emit('clear-followups')"
                >
                  <Trash2 class="h-3 w-3" />
                  清空追问
                </button>
              </div>

              <!-- Follow-up Turn History -->
              <div v-if="followups.length > 0" class="space-y-3">
                <div
                  v-for="(turn, tIdx) in followups"
                  :key="turn.id"
                  class="overflow-hidden rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/60"
                >
                  <!-- User Question Header -->
                  <div
                    class="flex items-start justify-between gap-3 border-b border-slate-200/80 dark:border-slate-800 bg-sky-50/70 dark:bg-sky-500/10 px-4 py-2.5"
                  >
                    <div class="min-w-0 flex items-start gap-2 text-xs">
                      <span
                        class="mt-0.5 shrink-0 rounded bg-sky-600 px-1.5 py-0.5 font-mono text-[10px] font-semibold text-white"
                      >
                        Q{{ tIdx + 1 }}
                      </span>
                      <p class="whitespace-pre-wrap font-medium text-slate-800 dark:text-slate-100">
                        {{ turn.question }}
                      </p>
                    </div>
                    <button
                      v-if="turn.answer && !turn.streaming"
                      type="button"
                      class="inline-flex shrink-0 items-center gap-1 rounded-md border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 px-2 py-0.5 text-[11px] text-slate-600 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800"
                      @click="copyTurnAnswer(turn.answer, turn.id)"
                    >
                      <Check
                        v-if="copiedTurnId === turn.id"
                        class="h-3 w-3 text-emerald-500"
                      />
                      <Copy v-else class="h-3 w-3" />
                      {{ copiedTurnId === turn.id ? "已复制" : "复制回复" }}
                    </button>
                  </div>

                  <!-- Follow-up SQL Guard Bar -->
                  <div
                    v-if="turn.sqlGuard && turn.sqlGuard.totalSqlBlocks > 0"
                    class="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-2 text-[11px]"
                    :class="
                      turn.sqlGuard.allReadOnly
                        ? 'border-emerald-500/25 bg-emerald-50/70 dark:bg-emerald-500/10 text-emerald-700 dark:text-emerald-300'
                        : 'border-amber-500/30 bg-amber-50/70 dark:bg-amber-500/10 text-amber-700 dark:text-amber-300'
                    "
                  >
                    <span class="flex items-center gap-1.5 font-medium">
                      <ShieldCheck v-if="turn.sqlGuard.allReadOnly" class="h-3.5 w-3.5" />
                      <ShieldAlert v-else class="h-3.5 w-3.5" />
                      {{
                        turn.sqlGuard.allReadOnly
                          ? `本轮 SQL 只读校验通过（${turn.sqlGuard.safeSqls.length} 条 SELECT）`
                          : `本轮拦截了 ${turn.sqlGuard.blockedStatements.length} 条非只读 SQL`
                      }}
                    </span>
                    <div
                      v-if="turn.sqlGuard.safeSqls.length > 0"
                      class="flex flex-wrap gap-1.5"
                    >
                      <button
                        v-for="(sql, sIdx) in turn.sqlGuard.safeSqls"
                        :key="sIdx"
                        type="button"
                        class="inline-flex items-center gap-1 rounded border border-emerald-500/35 bg-white dark:bg-slate-950/70 px-2 py-0.5 text-[10px] text-emerald-700 dark:text-emerald-200 hover:bg-emerald-50 dark:hover:bg-slate-900"
                        @click="copySql(sql, `${turn.id}-${sIdx}`)"
                      >
                        <Check
                          v-if="copiedSqlKey === `${turn.id}-${sIdx}`"
                          class="h-2.5 w-2.5 text-emerald-600 dark:text-emerald-400"
                        />
                        <Copy v-else class="h-2.5 w-2.5" />
                        {{
                          copiedSqlKey === `${turn.id}-${sIdx}`
                            ? "已复制"
                            : `复制 SQL #${sIdx + 1}`
                        }}
                      </button>
                    </div>
                  </div>

                  <!-- Assistant Answer Body -->
                  <div class="p-4">
                    <div
                      v-if="turn.error"
                      class="rounded-lg border border-rose-500/35 bg-rose-50 dark:bg-rose-500/10 px-3 py-2 text-xs text-rose-700 dark:text-rose-200"
                    >
                      追问失败：{{ turn.error }}
                    </div>
                    <div
                      v-else-if="turn.streaming && !turn.answer"
                      class="flex items-center gap-2 py-2 text-xs text-slate-500 dark:text-slate-400"
                    >
                      <Loader2 class="h-3.5 w-3.5 animate-spin text-sky-500" />
                      AI 正在结合上下文思考回复...
                    </div>
                    <div
                      v-else
                      class="markdown-body"
                      v-html="renderMarkdown(turn.answer)"
                    />
                  </div>
                </div>
              </div>

              <!-- Quick Follow-up Capsules & Free Input -->
              <div
                v-if="canFollowup"
                class="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/70 p-3.5 space-y-2.5"
              >
                <div class="flex flex-wrap items-center gap-1.5">
                  <span class="mr-0.5 text-[11px] text-slate-500 dark:text-slate-400">
                    快捷追问：
                  </span>
                  <button
                    v-for="pill in QUICK_FOLLOWUPS"
                    :key="pill.key"
                    type="button"
                    :disabled="followupLoading"
                    class="inline-flex items-center gap-1 rounded-full border border-slate-200 dark:border-slate-700 bg-slate-50 dark:bg-slate-800/80 px-2.5 py-1 text-[11px] font-medium text-slate-700 dark:text-slate-200 transition hover:border-sky-500/60 hover:bg-sky-50 hover:text-sky-700 dark:hover:border-sky-500/50 dark:hover:bg-sky-500/15 dark:hover:text-sky-300 disabled:opacity-50"
                    @click="submitFollowup(pill.prompt)"
                  >
                    <FileDiff v-if="pill.icon === 'diff'" class="h-3 w-3 text-sky-500" />
                    <Database v-else-if="pill.icon === 'sql'" class="h-3 w-3 text-emerald-500" />
                    <MessageCircle v-else-if="pill.icon === 'reply'" class="h-3 w-3 text-violet-500" />
                    <FlaskConical v-else class="h-3 w-3 text-amber-500" />
                    {{ pill.label }}
                  </button>
                </div>

                <div class="flex items-end gap-2">
                  <textarea
                    v-model="followupInput"
                    rows="2"
                    :disabled="followupLoading"
                    placeholder="输入追问内容（Enter 发送，Shift+Enter 换行），例如：把核查 SQL 改成 Oracle 方言并关联机构表..."
                    class="flex-1 resize-none rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-50 dark:bg-slate-950 px-3 py-2 text-xs text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none focus:ring-1 focus:ring-sky-500/30 disabled:opacity-60"
                    @keydown="handleFollowupKeydown"
                  />
                  <button
                    type="button"
                    :disabled="followupLoading || !followupInput.trim()"
                    class="inline-flex h-9 shrink-0 items-center gap-1.5 rounded-lg bg-sky-600 px-3.5 text-xs font-semibold text-white transition hover:bg-sky-500 disabled:opacity-50"
                    @click="submitFollowup()"
                  >
                    <Loader2 v-if="followupLoading" class="h-3.5 w-3.5 animate-spin" />
                    <Send v-else class="h-3.5 w-3.5" />
                    {{ followupLoading ? "回复中" : "发送追问" }}
                  </button>
                </div>
              </div>
            </div>
          </template>
        </div>

        <!-- Tab: Code Snippets -->
        <div v-else-if="activeTab === 'code'" class="space-y-4">
          <div
            v-if="!context || context.codeSnippets.length === 0"
            class="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/40 p-6 text-center text-xs text-slate-500 dark:text-slate-400"
          >
            未在本地工程中匹配到源码文件。请点击右上角「设置」确认已配置正确的本地
            Java 工程路径与业务包前缀。
          </div>

          <div
            v-for="snippet in context?.codeSnippets ?? []"
            :key="snippet.filePath + snippet.targetLine"
            class="overflow-hidden rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-950"
          >
            <div
              class="flex flex-col gap-1 border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900 px-4 py-2 text-xs"
            >
              <span class="font-mono font-semibold text-sky-700 dark:text-sky-300 break-all">
                {{ snippet.className }} (Line {{ snippet.targetLine }})
              </span>
              <span
                class="select-text break-all font-mono text-[11px] leading-snug text-slate-500 dark:text-slate-400"
                :title="snippet.filePath"
              >
                {{ snippet.filePath }}
              </span>
            </div>
            <pre
              class="overflow-x-auto p-3.5 font-mono text-[11px] leading-relaxed text-slate-800 dark:text-slate-200"
            >{{ snippet.code }}</pre>

            <div
              v-if="snippet.mapperXmlSnippet"
              class="border-t border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900/60 p-3.5"
            >
              <p class="mb-2 text-[11px] font-semibold text-amber-700 dark:text-amber-300">
                自动关联 MyBatis Mapper XML：{{ snippet.mapperXmlPath }}
              </p>
              <pre
                class="overflow-x-auto rounded-lg border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-950 p-3 font-mono text-[11px] text-slate-700 dark:text-slate-300"
              >{{ snippet.mapperXmlSnippet }}</pre>
            </div>
          </div>
        </div>

        <!-- Tab: DDL -->
        <div v-else-if="activeTab === 'ddl'" class="space-y-3">
          <div
            v-if="!context || context.ddlMatches.length === 0"
            class="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/40 p-6 text-center text-xs text-slate-500 dark:text-slate-400"
          >
            未匹配到相关表结构 DDL。请在「设置」中选择本地 `schema.sql` 文件。
          </div>

          <div
            v-for="ddl in context?.ddlMatches ?? []"
            :key="ddl.tableName"
            class="overflow-hidden rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-950"
          >
            <div
              class="border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900 px-4 py-2 font-mono text-xs font-semibold text-violet-700 dark:text-violet-300"
            >
              TABLE: {{ ddl.tableName }}
            </div>
            <pre
              class="overflow-x-auto p-3.5 font-mono text-[11px] leading-relaxed text-slate-800 dark:text-slate-300"
            >{{ ddl.ddl }}</pre>
          </div>
        </div>

        <!-- Tab: Sanitized Stack -->
        <div v-else-if="activeTab === 'stack'" class="space-y-3">
          <div class="flex items-center justify-between">
            <p class="text-xs text-slate-700 dark:text-slate-300">
              默认仅将<strong>脱敏后的堆栈</strong>发送给大模型，保障客户数据安全。
            </p>
            <button
              class="flex items-center gap-1.5 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700"
              @click="showSanitizedDetail = !showSanitizedDetail"
            >
              <EyeOff v-if="showSanitizedDetail" class="h-3.5 w-3.5" />
              <Eye v-else class="h-3.5 w-3.5" />
              {{ showSanitizedDetail ? "仅看脱敏后" : "对比原始堆栈" }}
            </button>
          </div>

          <div
            v-if="formattedSanitizedJson"
            class="overflow-hidden rounded-xl border border-amber-500/30 bg-white dark:bg-slate-950"
          >
            <div
              class="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 bg-amber-50 dark:bg-amber-500/10 px-3.5 py-2 text-xs font-semibold text-amber-800 dark:text-amber-300"
            >
              <span>业务 JSON 载荷美化预览（已脱敏）</span>
              <button
                type="button"
                class="inline-flex items-center gap-1 rounded border border-amber-400/40 bg-white dark:bg-slate-900 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:text-amber-300 hover:bg-amber-100/70 dark:hover:bg-amber-500/20"
                @click="copyFormattedJson"
              >
                <Check v-if="copiedJson" class="h-3 w-3 text-emerald-500" />
                <Copy v-else class="h-3 w-3" />
                {{ copiedJson ? "已复制 JSON" : "复制 JSON" }}
              </button>
            </div>
            <pre
              class="max-h-72 overflow-auto p-3.5 font-mono text-[11px] leading-relaxed text-slate-800 dark:text-slate-200"
            >{{ formattedSanitizedJson }}</pre>
          </div>

          <div
            class="grid gap-3"
            :class="showSanitizedDetail ? 'grid-cols-2' : 'grid-cols-1'"
          >
            <div
              class="overflow-hidden rounded-xl border border-emerald-500/30 bg-white dark:bg-slate-950"
            >
              <div
                class="border-b border-slate-200 dark:border-slate-800 bg-emerald-50 dark:bg-emerald-500/10 px-3.5 py-2 text-xs font-semibold text-emerald-700 dark:text-emerald-300"
              >
                脱敏后（发往大模型）
              </div>
              <pre
                class="overflow-x-auto p-3.5 font-mono text-[11px] leading-relaxed text-slate-800 dark:text-slate-200 whitespace-pre-wrap"
              >{{ context?.sanitized.sanitizedText }}</pre>
            </div>

            <div
              v-if="showSanitizedDetail"
              class="overflow-hidden rounded-xl border border-rose-500/30 bg-white dark:bg-slate-950"
            >
              <div
                class="border-b border-slate-200 dark:border-slate-800 bg-rose-50 dark:bg-rose-500/10 px-3.5 py-2 text-xs font-semibold text-rose-700 dark:text-rose-300"
              >
                脱敏前（仅留存本机）
              </div>
              <pre
                class="overflow-x-auto p-3.5 font-mono text-[11px] leading-relaxed text-slate-600 dark:text-slate-400 whitespace-pre-wrap"
              >{{ cluster.rawSample }}</pre>
            </div>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>
