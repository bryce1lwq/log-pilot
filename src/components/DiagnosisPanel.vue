<script setup lang="ts">
import { computed, ref } from "vue";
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
} from "lucide-vue-next";
import type {
  ErrorCluster,
  PreparedContext,
  SqlGuardReport,
} from "../types";

const props = defineProps<{
  cluster: ErrorCluster | null;
  context: PreparedContext | null;
  preparing: boolean;
  diagnosing: boolean;
  markdownReport: string;
  sqlGuard: SqlGuardReport | null;
}>();

const emit = defineEmits<{
  (e: "diagnose"): void;
  (e: "save-case"): void;
  (e: "inspect-in-search", cluster: ErrorCluster): void;
  (e: "track-trace-id", traceId: string): void;
}>();

const activeTab = ref<"ai" | "code" | "ddl" | "stack">("ai");
const showSanitizedDetail = ref(false);
const copiedSqlIndex = ref<number | null>(null);
const savedHint = ref(false);

const renderedHtml = computed(() => {
  if (!props.markdownReport) return "";
  return marked.parse(props.markdownReport, { async: false }) as string;
});

async function copyText(text: string, idx: number) {
  await navigator.clipboard.writeText(text);
  copiedSqlIndex.value = idx;
  setTimeout(() => {
    copiedSqlIndex.value = null;
  }, 1500);
}

function handleSaveCase() {
  emit("save-case");
  savedHint.value = true;
  setTimeout(() => {
    savedHint.value = false;
  }, 2000);
}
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
            <div class="flex items-center gap-2">
              <h2 class="truncate text-sm font-bold text-slate-900 dark:text-slate-100">
                {{ cluster.exceptionType }}
              </h2>
              <button
                type="button"
                :title="`在日志关键字检索中查看全部 ${cluster.count} 次报错及上下文`"
                class="group inline-flex shrink-0 items-center gap-1 rounded-full border border-rose-200/80 dark:border-rose-500/30 bg-rose-100 dark:bg-rose-500/20 px-2.5 py-0.5 font-mono text-[11px] font-semibold text-rose-700 dark:text-rose-300 transition hover:border-rose-400 hover:bg-rose-200 dark:hover:border-rose-400/70 dark:hover:bg-rose-500/35"
                @click="emit('inspect-in-search', cluster)"
              >
                <span>出现 {{ cluster.count }} 次</span>
                <ArrowUpRight
                  class="h-3 w-3 opacity-75 transition-transform group-hover:translate-x-0.5 group-hover:-translate-y-0.5 group-hover:opacity-100"
                />
              </button>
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
              {{ diagnosing ? "AI 诊断中..." : "开始 AI 诊断" }}
            </button>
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
        class="flex items-center gap-1 border-b border-slate-200 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-950/60 px-5 pt-2 text-xs shrink-0"
      >
        <button
          class="border-b-2 px-3 py-2 font-medium transition"
          :class="
            activeTab === 'ai'
              ? 'border-sky-500 text-sky-600 dark:border-sky-400 dark:text-sky-300'
              : 'border-transparent text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200'
          "
          @click="activeTab = 'ai'"
        >
          AI 诊断报告
        </button>
        <button
          class="border-b-2 px-3 py-2 font-medium transition"
          :class="
            activeTab === 'code'
              ? 'border-sky-500 text-sky-600 dark:border-sky-400 dark:text-sky-300'
              : 'border-transparent text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200'
          "
          @click="activeTab = 'code'"
        >
          定位源码 ({{ context?.codeSnippets.length ?? 0 }})
        </button>
        <button
          class="border-b-2 px-3 py-2 font-medium transition"
          :class="
            activeTab === 'ddl'
              ? 'border-sky-500 text-sky-600 dark:border-sky-400 dark:text-sky-300'
              : 'border-transparent text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200'
          "
          @click="activeTab = 'ddl'"
        >
          关联表 DDL ({{ context?.ddlMatches.length ?? 0 }})
        </button>
        <button
          class="border-b-2 px-3 py-2 font-medium transition"
          :class="
            activeTab === 'stack'
              ? 'border-sky-500 text-sky-600 dark:border-sky-400 dark:text-sky-300'
              : 'border-transparent text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200'
          "
          @click="activeTab = 'stack'"
        >
          脱敏堆栈对比
        </button>
      </div>

      <!-- Body -->
      <div class="flex-1 overflow-y-auto p-5">
        <div
          v-if="preparing"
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
                @click="copyText(sql, idx)"
              >
                <Check
                  v-if="copiedSqlIndex === idx"
                  class="h-3 w-3 text-emerald-600 dark:text-emerald-400"
                />
                <Copy v-else class="h-3 w-3" />
                {{
                  copiedSqlIndex === idx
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

          <div
            v-else
            class="markdown-body rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900/50 p-5"
            v-html="renderedHtml"
          />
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
              class="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900 px-4 py-2 text-xs"
            >
              <span class="font-mono font-semibold text-sky-700 dark:text-sky-300">
                {{ snippet.className }} (Line {{ snippet.targetLine }})
              </span>
              <span class="truncate text-[11px] text-slate-500 dark:text-slate-400 max-w-md">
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
