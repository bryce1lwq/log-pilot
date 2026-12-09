<script setup lang="ts">
import { computed, ref } from "vue";
import { marked } from "marked";
import {
  X,
  GitBranch,
  Sparkles,
  Loader2,
  ShieldCheck,
  ShieldAlert,
  Copy,
  Check,
  RefreshCw,
  CornerDownRight,
  ChevronDown,
  ChevronUp,
  Clock,
  AlertTriangle,
} from "lucide-vue-next";
import type { SqlGuardReport, TraceTimelineSummary } from "../types";

const props = defineProps<{
  open: boolean;
  traceId: string;
  preparing: boolean;
  analyzing: boolean;
  summary: TraceTimelineSummary | null;
  markdown: string;
  sqlGuard: SqlGuardReport | null;
  error: string | null;
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "reanalyze"): void;
  (
    e: "jump-line",
    payload: { lineNumber: number; filePath?: string | null }
  ): void;
}>();

const showTimeline = ref(false);
const copiedReport = ref(false);
const copiedSqlIdx = ref<number | null>(null);

const renderedHtml = computed(() => {
  if (!props.markdown) return "";
  return marked.parse(props.markdown, { async: false }) as string;
});

async function copyReport() {
  if (!props.markdown) return;
  await navigator.clipboard.writeText(props.markdown);
  copiedReport.value = true;
  setTimeout(() => {
    copiedReport.value = false;
  }, 1500);
}

async function copySql(sql: string, idx: number) {
  await navigator.clipboard.writeText(sql);
  copiedSqlIdx.value = idx;
  setTimeout(() => {
    if (copiedSqlIdx.value === idx) copiedSqlIdx.value = null;
  }, 1500);
}
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex justify-end bg-slate-950/50 backdrop-blur-[1px]"
    @mousedown.self="emit('close')"
  >
    <div
      class="flex h-full w-full max-w-3xl flex-col border-l border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-950 shadow-2xl"
    >
      <!-- Header -->
      <div
        class="flex shrink-0 items-start justify-between gap-3 border-b border-slate-200 dark:border-slate-800 bg-slate-50/90 dark:bg-slate-900/90 px-5 py-3.5"
      >
        <div class="min-w-0">
          <div class="flex flex-wrap items-center gap-2">
            <span
              class="inline-flex items-center gap-1 rounded-md bg-violet-100 dark:bg-violet-500/20 px-2 py-0.5 text-xs font-semibold text-violet-700 dark:text-violet-300"
            >
              <GitBranch class="h-3.5 w-3.5" />
              TraceId 链路级 AI 因果分析
            </span>
            <span
              class="break-all rounded bg-slate-200/80 dark:bg-slate-800 px-2 py-0.5 font-mono text-xs text-slate-800 dark:text-slate-200"
            >
              {{ summary?.traceId || traceId }}
            </span>
          </div>

          <div
            v-if="summary"
            class="mt-2 flex flex-wrap items-center gap-2 text-[11px] text-slate-600 dark:text-slate-400"
          >
            <span class="inline-flex items-center gap-1 font-mono">
              <Clock class="h-3 w-3" />
              {{ summary.firstTimestamp }} ~ {{ summary.lastTimestamp }}
            </span>
            <span
              v-if="summary.involvedFiles && summary.involvedFiles.length > 1"
              class="rounded bg-violet-100 dark:bg-violet-500/20 px-1.5 py-0.5 font-medium text-violet-700 dark:text-violet-300"
              :title="summary.involvedFiles.join('\n')"
            >
              跨 {{ summary.involvedFiles.length }} 个文件
            </span>
            <span
              class="rounded bg-slate-200/70 dark:bg-slate-800 px-1.5 py-0.5 font-mono text-slate-700 dark:text-slate-300"
            >
              共 {{ summary.totalEvents }} 条事件
            </span>
            <span
              v-if="summary.errorEvents > 0"
              class="rounded bg-rose-100 dark:bg-rose-500/20 px-1.5 py-0.5 font-mono font-semibold text-rose-700 dark:text-rose-300"
            >
              ERROR {{ summary.errorEvents }}
            </span>
            <span
              v-if="summary.warnEvents > 0"
              class="rounded bg-amber-100 dark:bg-amber-500/20 px-1.5 py-0.5 font-mono font-semibold text-amber-700 dark:text-amber-300"
            >
              WARN {{ summary.warnEvents }}
            </span>
            <span
              class="inline-flex items-center gap-1 rounded bg-emerald-50 dark:bg-emerald-500/15 px-1.5 py-0.5 text-emerald-700 dark:text-emerald-300"
            >
              <ShieldCheck class="h-3 w-3" />
              本地脱敏 {{ summary.sanitizedHits }} 处
            </span>
            <span
              v-if="summary.truncated"
              class="rounded bg-amber-100/80 dark:bg-amber-500/15 px-1.5 py-0.5 text-amber-700 dark:text-amber-300"
            >
              已智能裁剪超长节点
            </span>
          </div>
        </div>

        <div class="flex shrink-0 items-center gap-1.5">
          <button
            v-if="summary?.firstErrorLine"
            type="button"
            class="inline-flex items-center gap-1 rounded-lg border border-rose-300 dark:border-rose-500/40 bg-rose-50 dark:bg-rose-500/10 px-2.5 py-1.5 text-xs font-medium text-rose-700 dark:text-rose-300 transition hover:bg-rose-100 dark:hover:bg-rose-500/20"
            @click="
              emit('jump-line', {
                lineNumber: summary.firstErrorLine,
                filePath: summary.firstErrorFilePath ?? null,
              })
            "
          >
            <CornerDownRight class="h-3.5 w-3.5" />
            定位首次报错 L{{ summary.firstErrorLine }}
          </button>
          <button
            v-if="markdown && !analyzing"
            type="button"
            class="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700"
            @click="copyReport"
          >
            <Check v-if="copiedReport" class="h-3.5 w-3.5 text-emerald-500" />
            <Copy v-else class="h-3.5 w-3.5" />
            {{ copiedReport ? "已复制" : "复制报告" }}
          </button>
          <button
            v-if="summary && !preparing && !analyzing"
            type="button"
            title="重新执行 AI 链路因果分析"
            class="inline-flex items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-800 px-2.5 py-1.5 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-700"
            @click="emit('reanalyze')"
          >
            <RefreshCw class="h-3.5 w-3.5" />
            重析
          </button>
          <button
            type="button"
            class="rounded-lg p-1.5 text-slate-500 hover:bg-slate-200 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-slate-800 dark:hover:text-slate-100"
            @click="emit('close')"
          >
            <X class="h-4 w-4" />
          </button>
        </div>
      </div>

      <!-- Body -->
      <div class="flex-1 overflow-y-auto p-5 space-y-4">
        <div
          v-if="preparing"
          class="flex items-center justify-center py-16 text-xs text-slate-500 dark:text-slate-400"
        >
          <Loader2 class="mr-2 h-4 w-4 animate-spin text-violet-500" />
          Rust 正在流式抽取该 TraceId 的完整事件链、关联堆栈并完成本地脱敏...
        </div>

        <div
          v-else-if="error"
          class="flex items-start gap-2 rounded-xl border border-rose-500/35 bg-rose-50 dark:bg-rose-500/10 p-4 text-xs text-rose-700 dark:text-rose-200"
        >
          <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0" />
          <span>{{ error }}</span>
        </div>

        <template v-else>
          <!-- Collapsible Sanitized Timeline Preview -->
          <div
            v-if="summary"
            class="overflow-hidden rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-900/50"
          >
            <button
              type="button"
              class="flex w-full items-center justify-between px-4 py-2.5 text-xs font-medium text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-900"
              @click="showTimeline = !showTimeline"
            >
              <span>查看发往大模型的已脱敏链路时间线（共 {{ summary.totalEvents }} 条事件）</span>
              <ChevronUp v-if="showTimeline" class="h-3.5 w-3.5" />
              <ChevronDown v-else class="h-3.5 w-3.5" />
            </button>
            <pre
              v-if="showTimeline"
              class="max-h-64 overflow-auto border-t border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-950 p-3.5 font-mono text-[11px] leading-relaxed text-slate-700 dark:text-slate-300 whitespace-pre-wrap"
            >{{ summary.timelinePreview }}</pre>
          </div>

          <!-- SQL Guard Report -->
          <div
            v-if="sqlGuard && sqlGuard.totalSqlBlocks > 0"
            class="rounded-xl border p-3.5"
            :class="
              sqlGuard.allReadOnly
                ? 'border-emerald-500/35 bg-emerald-50 dark:bg-emerald-500/10'
                : 'border-amber-500/40 bg-amber-50 dark:bg-amber-500/10'
            "
          >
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
                    ? `SQL 只读护栏已通过：提取 ${sqlGuard.safeSqls.length} 条安全 SELECT 语句`
                    : `护栏拦截了 ${sqlGuard.blockedStatements.length} 条非只读 SQL，请人工复核`
                }}
              </span>
            </div>
            <div v-if="sqlGuard.safeSqls.length > 0" class="mt-2 flex flex-wrap gap-2">
              <button
                v-for="(sql, idx) in sqlGuard.safeSqls"
                :key="idx"
                type="button"
                class="inline-flex items-center gap-1 rounded-lg border border-emerald-500/30 bg-white dark:bg-slate-950/70 px-2.5 py-1 text-[11px] text-emerald-700 dark:text-emerald-200 hover:bg-emerald-50 dark:hover:bg-slate-900"
                @click="copySql(sql, idx)"
              >
                <Check v-if="copiedSqlIdx === idx" class="h-3 w-3 text-emerald-600" />
                <Copy v-else class="h-3 w-3" />
                {{ copiedSqlIdx === idx ? "已复制 SQL" : `复制核查 SQL #${idx + 1}` }}
              </button>
            </div>
          </div>

          <!-- Streaming / Rendered Analysis Report -->
          <div
            v-if="analyzing && !markdown"
            class="flex items-center justify-center rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/50 py-14 text-xs text-slate-500 dark:text-slate-400"
          >
            <Loader2 class="mr-2 h-4 w-4 animate-spin text-violet-500" />
            AI 正在串联整条请求时间线，区分源头根因与次生级联报错...
          </div>

          <div
            v-else-if="markdown"
            class="markdown-body rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/50 p-5"
            v-html="renderedHtml"
          />

          <div
            v-else
            class="flex flex-col items-center justify-center rounded-xl border border-slate-200 dark:border-slate-800 py-12 text-xs text-slate-500"
          >
            <Sparkles class="mb-2 h-6 w-6 text-violet-400" />
            <span>暂无分析结果，请点击右上角「重析」重试。</span>
          </div>
        </template>
      </div>
    </div>
  </div>
</template>
