<script setup lang="ts">
import { computed } from "vue";
import { marked } from "marked";
import {
  Sparkles,
  Loader2,
  AlertTriangle,
  Layers,
  ShieldCheck,
  Search,
  GitBranch,
  ArrowUpRight,
  Clock,
} from "lucide-vue-next";
import type { SoftErrorAnalysisSummary, SoftErrorGroupSummary } from "../types";

const props = defineProps<{
  preparing: boolean;
  analyzing: boolean;
  summary: SoftErrorAnalysisSummary | null;
  markdown: string;
  error: string | null;
  showStartPrompt?: boolean;
}>();

const emit = defineEmits<{
  (e: "start-ai"): void;
  (e: "select-cluster-id", clusterId: string): void;
  (e: "search-keyword", keyword: string): void;
  (e: "analyze-trace", traceId: string): void;
}>();

const renderedHtml = computed(() => {
  if (!props.markdown) return "";
  return marked.parse(props.markdown, { async: false }) as string;
});

function handleLocateGroup(group: SoftErrorGroupSummary) {
  const kw =
    group.bizCode?.trim() ||
    group.sourceLocation?.trim() ||
    group.bizMsg.slice(0, 24).trim();
  if (kw) {
    emit("search-keyword", kw);
  }
}
</script>

<template>
  <div class="space-y-4">
    <!-- Preparing State -->
    <div
      v-if="preparing"
      class="flex items-center justify-center gap-2 rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-900/50 py-14 text-xs text-slate-500 dark:text-slate-400"
    >
      <Loader2 class="h-4 w-4 animate-spin text-amber-500" />
      <span>Rust 正在本地抽样提取业务失败码并执行敏感信息脱敏...</span>
    </div>

    <!-- Local Instant Stats + Groups Table -->
    <template v-else-if="summary">
      <!-- KPI Strip -->
      <div
        class="grid grid-cols-2 sm:grid-cols-4 gap-2.5 rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/60 p-3.5 text-xs"
      >
        <div>
          <p class="text-[10.5px] text-slate-500 dark:text-slate-400">
            识别软报错总数
          </p>
          <p class="mt-0.5 font-mono text-base font-bold text-amber-700 dark:text-amber-300">
            {{ summary.totalSoftErrors.toLocaleString() }}
          </p>
        </div>
        <div>
          <p class="text-[10.5px] text-slate-500 dark:text-slate-400">
            聚合失败分组 / 错误码
          </p>
          <p class="mt-0.5 font-mono text-base font-bold text-slate-800 dark:text-slate-100">
            {{ summary.uniqueGroups }}
            <span class="text-xs font-normal text-slate-500">
              / {{ summary.uniqueBizCodes }} 码
            </span>
          </p>
        </div>
        <div>
          <p class="text-[10.5px] text-slate-500 dark:text-slate-400">
            时间跨度
          </p>
          <p
            class="mt-1 truncate font-mono text-[11px] text-slate-700 dark:text-slate-300"
            :title="`${summary.firstTimestamp} ~ ${summary.lastTimestamp}`"
          >
            {{ summary.firstTimestamp }}
          </p>
          <p class="truncate font-mono text-[10px] text-slate-400">
            ~ {{ summary.lastTimestamp }}
          </p>
        </div>
        <div>
          <p class="text-[10.5px] text-slate-500 dark:text-slate-400">
            本地安全脱敏
          </p>
          <p class="mt-1 flex items-center gap-1 font-mono text-xs font-semibold text-emerald-700 dark:text-emerald-300">
            <ShieldCheck class="h-3.5 w-3.5 shrink-0" />
            已脱敏 {{ summary.sanitizedHits }} 处
          </p>
          <p class="text-[10px] text-slate-400">
            扫描 {{ summary.totalScannedLines.toLocaleString() }} 行
          </p>
        </div>
      </div>

      <!-- Empty Soft Errors State -->
      <div
        v-if="summary.groups.length === 0"
        class="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/50 p-8 text-center text-xs text-slate-500 dark:text-slate-400"
      >
        <Layers class="mx-auto mb-2.5 h-7 w-7 text-slate-300 dark:text-slate-700" />
        <p class="font-medium text-slate-700 dark:text-slate-200">
          当前范围内未识别到非堆栈软报错或业务失败记录
        </p>
        <p class="mt-1 text-[11px]">
          默认扫描仅统计 <code class="font-mono">ERROR</code> / <code class="font-mono">[E]</code> 级别非堆栈报错；如需分析特定时间窗或关键字，可在「日志关键字检索」页筛选后点击「AI 业务异常归纳」。
        </p>
      </div>

      <!-- Local Top Business Failure Groups -->
      <div
        v-else
        class="overflow-hidden rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/60"
      >
        <div
          class="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 bg-slate-50/90 dark:bg-slate-900 px-3.5 py-2 text-[11px]"
        >
          <span class="font-semibold text-slate-700 dark:text-slate-200">
            本地业务失败码分布（Top {{ summary.groups.length }} · 点击可定位日志或单类诊断）
          </span>
          <span
            v-if="summary.truncated"
            class="rounded bg-amber-100 dark:bg-amber-500/20 px-1.5 py-0.5 text-[10px] text-amber-800 dark:text-amber-300"
          >
            已截取高频 Top 分组
          </span>
        </div>

        <div class="max-h-72 divide-y divide-slate-200/80 dark:divide-slate-800 overflow-y-auto">
          <div
            v-for="group in summary.groups"
            :key="group.key"
            class="px-3.5 py-2.5 transition hover:bg-slate-50/90 dark:hover:bg-slate-800/40"
          >
            <div class="flex flex-wrap items-center justify-between gap-2">
              <div class="flex min-w-0 flex-wrap items-center gap-1.5">
                <span
                  v-if="group.bizCode"
                  class="rounded border border-orange-300/80 bg-orange-50 dark:border-orange-500/35 dark:bg-orange-500/15 px-1.5 py-0.5 font-mono text-[11px] font-semibold text-orange-700 dark:text-orange-300"
                >
                  code: {{ group.bizCode }}
                </span>
                <span
                  v-else
                  class="rounded border border-amber-300/80 bg-amber-50 dark:border-amber-500/35 dark:bg-amber-500/15 px-1.5 py-0.5 text-[10.5px] font-semibold text-amber-800 dark:text-amber-300"
                >
                  无业务码
                </span>
                <span
                  v-if="group.sourceLocation"
                  class="rounded bg-sky-50 dark:bg-sky-500/15 px-1.5 py-0.5 font-mono text-[10.5px] text-sky-700 dark:text-sky-300"
                >
                  {{ group.sourceLocation }}
                </span>
                <span
                  class="rounded bg-slate-100 dark:bg-slate-800 px-1.5 py-0.5 font-mono text-[10px] text-slate-600 dark:text-slate-400"
                >
                  {{ group.logLevel || "ERROR" }}
                </span>
              </div>

              <div class="flex shrink-0 items-center gap-1.5">
                <span
                  class="font-mono text-[11px] font-semibold text-amber-700 dark:text-amber-300"
                >
                  ×{{ group.count }}
                  <span class="font-normal text-slate-400">
                    ({{ group.ratio.toFixed(1) }}%)
                  </span>
                </span>
                <button
                  type="button"
                  title="在日志关键字检索中定位该错误码/来源"
                  class="inline-flex items-center gap-0.5 rounded border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-800 px-1.5 py-0.5 text-[10.5px] text-slate-600 dark:text-slate-300 hover:border-sky-400 hover:text-sky-600 dark:hover:text-sky-300"
                  @click="handleLocateGroup(group)"
                >
                  <Search class="h-2.5 w-2.5" />
                  检索
                </button>
                <button
                  v-if="group.clusterId"
                  type="button"
                  title="切入该非堆栈报错的单类源码与 AI 诊断"
                  class="inline-flex items-center gap-0.5 rounded border border-amber-300/80 dark:border-amber-500/40 bg-amber-50 dark:bg-amber-500/15 px-1.5 py-0.5 text-[10.5px] font-medium text-amber-800 dark:text-amber-300 hover:bg-amber-100 dark:hover:bg-amber-500/25"
                  @click="emit('select-cluster-id', group.clusterId)"
                >
                  单类诊断
                  <ArrowUpRight class="h-2.5 w-2.5" />
                </button>
              </div>
            </div>

            <!-- Ratio Bar -->
            <div
              class="mt-1.5 h-1.5 w-full overflow-hidden rounded-full bg-slate-100 dark:bg-slate-800"
            >
              <div
                class="h-full rounded-full bg-amber-500/80 dark:bg-amber-400/80 transition-all"
                :style="{ width: `${Math.max(3, Math.min(100, group.ratio))}%` }"
              />
            </div>

            <p
              class="mt-1.5 line-clamp-2 text-[11px] text-slate-700 dark:text-slate-300"
              :title="group.bizMsg"
            >
              {{ group.bizMsg }}
            </p>

            <!-- TraceId & Biz Keys Clues -->
            <div
              class="mt-1.5 flex flex-wrap items-center gap-1.5 text-[10px] text-slate-500"
            >
              <span class="inline-flex items-center gap-1">
                <Clock class="h-2.5 w-2.5" />
                {{ group.firstSeen }} ~ {{ group.lastSeen }}
              </span>
              <button
                v-for="tid in group.sampleTraceIds.slice(0, 2)"
                :key="tid"
                type="button"
                :title="`发起 TraceId ${tid} 全链路 AI 因果分析`"
                class="inline-flex items-center gap-0.5 rounded border border-violet-300/70 dark:border-violet-500/35 bg-violet-50 dark:bg-violet-500/15 px-1.5 py-0.5 font-mono text-[10px] text-violet-700 dark:text-violet-300 hover:bg-violet-100 dark:hover:bg-violet-500/25"
                @click="emit('analyze-trace', tid)"
              >
                <GitBranch class="h-2.5 w-2.5" />
                {{ tid }}
              </button>
              <span
                v-for="bk in group.sampleBizKeys.slice(0, 2)"
                :key="bk"
                class="rounded border border-slate-200 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-1.5 py-0.5 font-mono text-[10px] text-slate-600 dark:text-slate-300"
              >
                单据: {{ bk }}
              </span>
            </div>
          </div>
        </div>
      </div>

      <!-- Prompt Card before AI Induction starts (inline tab mode) -->
      <div
        v-if="showStartPrompt && summary.groups.length > 0 && !markdown && !analyzing && !error"
        class="rounded-xl border border-amber-300/60 dark:border-amber-500/30 bg-amber-50/60 dark:bg-amber-500/10 p-6 text-center"
      >
        <p class="text-sm font-medium text-slate-800 dark:text-slate-100">
          本地已聚合 {{ summary.uniqueGroups }} 组非堆栈软报错（含 {{ summary.uniqueBizCodes }} 个业务错误码）
        </p>
        <p class="mt-1 text-xs text-slate-500 dark:text-slate-400">
          点击「开始 AI 业务归纳」，由大模型基于已脱敏抽样结果汇总错误码语义归并、区分业务拦截与系统异常，并生成可发群简报。
        </p>
        <button
          type="button"
          class="mt-3.5 inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-4 py-1.5 text-xs font-semibold text-white transition hover:bg-amber-500"
          @click="emit('start-ai')"
        >
          <Sparkles class="h-3.5 w-3.5" />
          开始 AI 业务异常归纳
        </button>
      </div>
    </template>

    <!-- Error Banner -->
    <div
      v-if="error"
      class="flex items-start gap-2 rounded-xl border border-rose-500/40 bg-rose-50 dark:bg-rose-500/10 p-3.5 text-xs text-rose-700 dark:text-rose-200"
    >
      <AlertTriangle class="mt-0.5 h-4 w-4 shrink-0" />
      <div class="min-w-0 break-words">{{ error }}</div>
    </div>

    <!-- Streaming Loading Hint -->
    <div
      v-if="analyzing && !markdown"
      class="flex items-center justify-center gap-2 rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50/70 dark:bg-slate-900/50 py-10 text-xs text-slate-500 dark:text-slate-400"
    >
      <Loader2 class="h-4 w-4 animate-spin text-amber-500" />
      <span>AI 正在归纳业务错误码分布、区分业务拦截与系统异常并生成简报...</span>
    </div>

    <!-- AI Markdown Report -->
    <div v-if="markdown" class="space-y-2">
      <div class="flex items-center gap-1.5 text-xs font-semibold text-slate-700 dark:text-slate-200">
        <Sparkles class="h-3.5 w-3.5 text-amber-500" />
        <span>AI 业务异常深度归纳报告</span>
        <Loader2 v-if="analyzing" class="h-3 w-3 animate-spin text-amber-500" />
      </div>
      <div
        class="markdown-body rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/60 p-5"
        v-html="renderedHtml"
      />
    </div>
  </div>
</template>
