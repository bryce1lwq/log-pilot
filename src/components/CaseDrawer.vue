<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { marked } from "marked";
import {
  X,
  Trash2,
  BookOpen,
  Search,
  ArrowLeft,
  ChevronRight,
  Copy,
  Check,
  Database,
  FileText,
  StickyNote,
  ChevronDown,
  ChevronUp,
  Save,
  MessageSquareText,
} from "lucide-vue-next";
import type { DiagnosisCase } from "../types";

const props = defineProps<{
  open: boolean;
  cases: DiagnosisCase[];
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "update", updated: DiagnosisCase): void;
  (e: "delete", caseId: string): void;
}>();

const keyword = ref("");
const selectedId = ref<string | null>(null);
const noteDraft = ref("");
const showStack = ref(false);
const copiedKey = ref<string | null>(null);

const selectedCase = computed<DiagnosisCase | null>(() => {
  if (!selectedId.value) return null;
  return props.cases.find((c) => c.id === selectedId.value) ?? null;
});

const filteredCases = computed(() => {
  const q = keyword.value.trim().toLowerCase();
  if (!q) return props.cases;
  return props.cases.filter((c) =>
    [
      c.exceptionType,
      c.fingerprint,
      c.summary,
      c.rootCause,
      c.fullReport ?? "",
      c.verifySql,
      c.note ?? "",
    ]
      .join("\n")
      .toLowerCase()
      .includes(q)
  );
});

const detailMarkdown = computed(() => {
  if (!selectedCase.value) return "";
  return (
    selectedCase.value.fullReport?.trim() ||
    selectedCase.value.rootCause?.trim() ||
    ""
  );
});

const renderedDetailHtml = computed(() => {
  if (!detailMarkdown.value) return "";
  return marked.parse(detailMarkdown.value, { async: false }) as string;
});

const isLegacyTruncated = computed(() => {
  if (!selectedCase.value) return false;
  return !selectedCase.value.fullReport?.trim();
});

const noteDirty = computed(() => {
  if (!selectedCase.value) return false;
  return noteDraft.value.trim() !== (selectedCase.value.note ?? "").trim();
});

watch(
  () => props.open,
  (isOpen) => {
    if (!isOpen) {
      selectedId.value = null;
      showStack.value = false;
      copiedKey.value = null;
    }
  }
);

watch(selectedCase, (val) => {
  if (val) {
    noteDraft.value = val.note ?? "";
    showStack.value = false;
  } else {
    noteDraft.value = "";
  }
});

function shortException(full: string): string {
  const idx = full.lastIndexOf(".");
  return idx >= 0 ? full.slice(idx + 1) : full;
}

function previewText(item: DiagnosisCase): string {
  const raw = item.rootCause || item.fullReport || "";
  return raw
    .replace(/```[\s\S]*?```/g, " ")
    .replace(/#{1,6}\s*/g, "")
    .replace(/\*\*(.*?)\*\*/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/\s+/g, " ")
    .trim();
}

function openDetail(item: DiagnosisCase) {
  selectedId.value = item.id;
}

function backToList() {
  selectedId.value = null;
}

async function copyContent(key: string, text: string) {
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    copiedKey.value = key;
    setTimeout(() => {
      if (copiedKey.value === key) copiedKey.value = null;
    }, 1500);
  } catch (err) {
    console.error("copy failed:", err);
  }
}

function handleSaveNote() {
  if (!selectedCase.value) return;
  emit("update", {
    ...selectedCase.value,
    note: noteDraft.value.trim(),
  });
}

function handleDelete(caseId: string) {
  if (selectedId.value === caseId) {
    selectedId.value = null;
  }
  emit("delete", caseId);
}

function handleKeydown(e: KeyboardEvent) {
  if (!props.open || e.key !== "Escape") return;
  if (selectedId.value) {
    backToList();
  } else {
    emit("close");
  }
}

onMounted(() => {
  window.addEventListener("keydown", handleKeydown);
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleKeydown);
});
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex justify-end bg-slate-950/45 dark:bg-black/60 backdrop-blur-sm"
    @mousedown.self="emit('close')"
  >
    <div
      class="flex h-full w-full flex-col border-l border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 shadow-2xl transition-[max-width] duration-200"
      :class="selectedCase ? 'max-w-3xl' : 'max-w-xl'"
    >
      <!-- Header -->
      <div
        class="flex shrink-0 items-center justify-between gap-3 border-b border-slate-200 dark:border-slate-800 px-5 py-3.5"
      >
        <div class="flex min-w-0 items-center gap-2">
          <button
            v-if="selectedCase"
            type="button"
            class="flex shrink-0 items-center gap-1 rounded-lg border border-slate-300 dark:border-slate-700 bg-slate-100 dark:bg-slate-800 px-2.5 py-1 text-xs text-slate-700 dark:text-slate-200 hover:bg-slate-200 dark:hover:bg-slate-700"
            @click="backToList"
          >
            <ArrowLeft class="h-3.5 w-3.5" />
            返回列表
          </button>
          <BookOpen
            v-else
            class="h-4 w-4 shrink-0 text-sky-600 dark:text-sky-400"
          />
          <h3
            class="truncate text-sm font-semibold text-slate-900 dark:text-slate-100"
          >
            {{
              selectedCase
                ? `案例详情 · ${shortException(selectedCase.exceptionType)}`
                : `团队历史排障案例库 (${cases.length})`
            }}
          </h3>
        </div>
        <button
          type="button"
          class="shrink-0 rounded-lg p-1 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100"
          @click="emit('close')"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <!-- Detail View -->
      <div
        v-if="selectedCase"
        class="flex-1 space-y-4 overflow-y-auto p-5 text-xs"
      >
        <!-- Case Metadata & Actions -->
        <div
          class="rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/70 p-4"
        >
          <div class="flex items-start justify-between gap-3">
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-2">
                <span
                  class="text-sm font-bold text-rose-600 dark:text-rose-300 break-all"
                >
                  {{ selectedCase.exceptionType }}
                </span>
                <span
                  class="rounded bg-slate-200/80 dark:bg-slate-800 px-2 py-0.5 font-mono text-[10px] text-slate-600 dark:text-slate-400"
                >
                  {{ selectedCase.createdAt }}
                </span>
              </div>
              <p
                v-if="selectedCase.summary"
                class="mt-1.5 text-xs leading-relaxed text-slate-700 dark:text-slate-300 select-text break-words"
              >
                {{ selectedCase.summary }}
              </p>
              <p
                class="mt-1.5 font-mono text-[11px] text-slate-500 break-all select-text"
              >
                指纹：{{ selectedCase.fingerprint }}
              </p>
            </div>
          </div>

          <div
            class="mt-3 flex flex-wrap items-center justify-between gap-2 border-t border-slate-200 dark:border-slate-800 pt-3"
          >
            <div class="flex flex-wrap items-center gap-2">
              <button
                type="button"
                class="flex items-center gap-1.5 rounded-lg border border-sky-500/35 bg-sky-50 dark:bg-sky-500/10 px-2.5 py-1 text-[11px] font-medium text-sky-700 dark:text-sky-300 hover:bg-sky-100 dark:hover:bg-sky-500/20"
                @click="copyContent('report', detailMarkdown)"
              >
                <Check
                  v-if="copiedKey === 'report'"
                  class="h-3.5 w-3.5 text-emerald-500"
                />
                <Copy v-else class="h-3.5 w-3.5" />
                {{ copiedKey === "report" ? "已复制报告" : "复制完整报告" }}
              </button>

              <button
                v-if="selectedCase.verifySql"
                type="button"
                class="flex items-center gap-1.5 rounded-lg border border-emerald-500/35 bg-emerald-50 dark:bg-emerald-500/10 px-2.5 py-1 text-[11px] font-medium text-emerald-700 dark:text-emerald-300 hover:bg-emerald-100 dark:hover:bg-emerald-500/20"
                @click="copyContent('sql', selectedCase.verifySql)"
              >
                <Check
                  v-if="copiedKey === 'sql'"
                  class="h-3.5 w-3.5 text-emerald-500"
                />
                <Database v-else class="h-3.5 w-3.5" />
                {{ copiedKey === "sql" ? "已复制 SQL" : "复制核查 SQL" }}
              </button>

              <button
                v-if="selectedCase.replyTemplate"
                type="button"
                class="flex items-center gap-1.5 rounded-lg border border-violet-500/35 bg-violet-50 dark:bg-violet-500/10 px-2.5 py-1 text-[11px] font-medium text-violet-700 dark:text-violet-300 hover:bg-violet-100 dark:hover:bg-violet-500/20"
                @click="copyContent('reply', selectedCase.replyTemplate)"
              >
                <Check
                  v-if="copiedKey === 'reply'"
                  class="h-3.5 w-3.5 text-emerald-500"
                />
                <MessageSquareText v-else class="h-3.5 w-3.5" />
                {{ copiedKey === "reply" ? "已复制话术" : "复制回复话术" }}
              </button>
            </div>

            <button
              type="button"
              class="flex items-center gap-1 rounded-lg border border-rose-500/30 px-2.5 py-1 text-[11px] text-rose-600 dark:text-rose-400 hover:bg-rose-50 dark:hover:bg-rose-500/10"
              @click="handleDelete(selectedCase.id)"
            >
              <Trash2 class="h-3.5 w-3.5" />
              删除案例
            </button>
          </div>
        </div>

        <!-- Legacy Case Notice -->
        <div
          v-if="isLegacyTruncated"
          class="rounded-lg border border-amber-500/35 bg-amber-50 dark:bg-amber-500/10 px-3.5 py-2.5 text-[11px] text-amber-800 dark:text-amber-200"
        >
          该案例由旧版本沉淀，仅保存了前 320 字摘要；新沉淀的案例将自动保留完整的 AI 诊断报告与脱敏堆栈。你也可以在下方「人工补充结论」中完善该案例。
        </div>

        <!-- Full Markdown Report -->
        <div
          class="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-950/60 overflow-hidden"
        >
          <div
            class="flex items-center gap-2 border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-900 px-4 py-2 text-xs font-semibold text-slate-700 dark:text-slate-200"
          >
            <FileText class="h-3.5 w-3.5 text-sky-600 dark:text-sky-400" />
            {{ isLegacyTruncated ? "历史诊断摘要" : "完整 AI 诊断报告" }}
          </div>
          <div
            class="markdown-body p-4 select-text"
            v-html="renderedDetailHtml"
          />
        </div>

        <!-- Extracted Read-Only Verify SQL -->
        <div
          v-if="selectedCase.verifySql"
          class="rounded-xl border border-emerald-500/30 bg-white dark:bg-slate-950 overflow-hidden"
        >
          <div
            class="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 bg-emerald-50/80 dark:bg-emerald-500/10 px-4 py-2"
          >
            <span
              class="flex items-center gap-1.5 text-xs font-semibold text-emerald-700 dark:text-emerald-300"
            >
              <Database class="h-3.5 w-3.5" />
              只读核查 SQL
            </span>
            <button
              type="button"
              class="flex items-center gap-1 rounded px-2 py-0.5 text-[11px] text-emerald-700 dark:text-emerald-300 hover:bg-emerald-100 dark:hover:bg-emerald-500/20"
              @click="copyContent('sql-box', selectedCase.verifySql)"
            >
              <Check v-if="copiedKey === 'sql-box'" class="h-3 w-3" />
              <Copy v-else class="h-3 w-3" />
              {{ copiedKey === "sql-box" ? "已复制" : "复制 SQL" }}
            </button>
          </div>
          <pre
            class="overflow-x-auto p-3.5 font-mono text-[11px] leading-relaxed text-emerald-800 dark:text-emerald-300 select-text"
          >{{ selectedCase.verifySql }}</pre>
        </div>

        <!-- Manual Resolution Notes -->
        <div
          class="rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-950/60 p-4"
        >
          <div class="mb-2 flex items-center justify-between gap-2">
            <span
              class="flex items-center gap-1.5 text-xs font-semibold text-slate-800 dark:text-slate-200"
            >
              <StickyNote class="h-3.5 w-3.5 text-violet-600 dark:text-violet-400" />
              人工补充结论 / 实际修复记录
            </span>
            <button
              type="button"
              :disabled="!noteDirty"
              class="flex items-center gap-1 rounded-lg bg-sky-600 px-2.5 py-1 text-[11px] font-medium text-white hover:bg-sky-500 disabled:opacity-40"
              @click="handleSaveNote"
            >
              <Save class="h-3 w-3" />
              保存备注
            </button>
          </div>
          <textarea
            v-model="noteDraft"
            rows="3"
            placeholder="记录线上最终核实的原因、改表/发版单号或实际修复方案。保存后，下次遇到同类异常时会自动注入给 AI 作为高权重参考。"
            class="w-full resize-y rounded-lg border border-slate-300 dark:border-slate-700 bg-white dark:bg-slate-950 p-2.5 text-xs leading-relaxed text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
          />
        </div>

        <!-- Collapsible Sanitized Stack -->
        <div
          v-if="selectedCase.sanitizedStack"
          class="rounded-xl border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-950 overflow-hidden"
        >
          <button
            type="button"
            class="flex w-full items-center justify-between bg-slate-50 dark:bg-slate-900 px-4 py-2.5 text-left text-xs font-semibold text-slate-700 dark:text-slate-200 hover:bg-slate-100 dark:hover:bg-slate-800/80"
            @click="showStack = !showStack"
          >
            <span>关联脱敏堆栈（沉淀时的异常样本）</span>
            <ChevronUp v-if="showStack" class="h-4 w-4 text-slate-400" />
            <ChevronDown v-else class="h-4 w-4 text-slate-400" />
          </button>
          <pre
            v-if="showStack"
            class="max-h-72 overflow-auto border-t border-slate-200 dark:border-slate-800 p-3.5 font-mono text-[11px] leading-relaxed text-slate-700 dark:text-slate-300 whitespace-pre-wrap select-text"
          >{{ selectedCase.sanitizedStack }}</pre>
        </div>
      </div>

      <!-- List View -->
      <div v-else class="flex flex-1 flex-col overflow-hidden">
        <div
          v-if="cases.length > 0"
          class="shrink-0 border-b border-slate-200 dark:border-slate-800 px-4 py-2.5"
        >
          <div class="relative">
            <Search
              class="pointer-events-none absolute left-2.5 top-2.5 h-3.5 w-3.5 text-slate-400 dark:text-slate-500"
            />
            <input
              v-model="keyword"
              type="text"
              placeholder="搜索异常类名、根因关键字、SQL 或备注..."
              class="w-full rounded-lg border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950 py-1.5 pl-8 pr-3 text-xs text-slate-800 dark:text-slate-200 placeholder-slate-400 dark:placeholder-slate-500 focus:border-sky-500 focus:outline-none"
            />
          </div>
        </div>

        <div class="flex-1 space-y-3 overflow-y-auto p-4">
          <div
            v-if="cases.length === 0"
            class="py-16 text-center text-xs text-slate-500"
          >
            暂无已沉淀案例。完成一次 AI 诊断后点击「沉淀案例」，下次遇到同类异常将自动注入历史经验。
          </div>

          <div
            v-else-if="filteredCases.length === 0"
            class="py-12 text-center text-xs text-slate-500"
          >
            未匹配到符合条件的案例
          </div>

          <div
            v-for="item in filteredCases"
            :key="item.id"
            role="button"
            tabindex="0"
            class="group cursor-pointer rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50/80 dark:bg-slate-950/70 p-3.5 text-xs transition hover:border-sky-500/60 hover:bg-white dark:hover:border-sky-500/50 dark:hover:bg-slate-900"
            @click="openDetail(item)"
            @keydown.enter="openDetail(item)"
          >
            <div class="flex items-start justify-between gap-2">
              <div class="min-w-0 flex-1">
                <p
                  class="truncate font-semibold text-rose-600 dark:text-rose-300"
                  :title="item.exceptionType"
                >
                  {{ item.exceptionType }}
                </p>
                <p
                  class="mt-0.5 truncate font-mono text-[10px] text-slate-500"
                  :title="item.fingerprint"
                >
                  {{ item.fingerprint }} · {{ item.createdAt }}
                </p>
              </div>
              <button
                type="button"
                class="shrink-0 rounded p-1 text-slate-400 dark:text-slate-500 hover:bg-slate-200 dark:hover:bg-slate-800 hover:text-rose-600 dark:hover:text-rose-400"
                title="删除案例"
                @click.stop="handleDelete(item.id)"
              >
                <Trash2 class="h-3.5 w-3.5" />
              </button>
            </div>

            <p
              class="mt-2 line-clamp-2 leading-relaxed text-slate-700 dark:text-slate-300"
            >
              {{ previewText(item) }}
            </p>

            <pre
              v-if="item.verifySql"
              class="mt-2 max-h-20 overflow-hidden rounded border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-2 font-mono text-[10px] text-emerald-700 dark:text-emerald-300"
            >{{ item.verifySql }}</pre>

            <div class="mt-2.5 flex items-center justify-between gap-2">
              <div class="flex flex-wrap items-center gap-1.5 text-[10px]">
                <span
                  v-if="item.fullReport"
                  class="rounded bg-sky-100 dark:bg-sky-500/15 px-1.5 py-0.5 text-sky-700 dark:text-sky-300"
                >
                  完整报告
                </span>
                <span
                  v-else
                  class="rounded bg-amber-100 dark:bg-amber-500/15 px-1.5 py-0.5 text-amber-700 dark:text-amber-300"
                >
                  旧版摘要
                </span>
                <span
                  v-if="item.verifySql"
                  class="rounded bg-emerald-100 dark:bg-emerald-500/15 px-1.5 py-0.5 text-emerald-700 dark:text-emerald-300"
                >
                  含核查 SQL
                </span>
                <span
                  v-if="item.note"
                  class="rounded bg-violet-100 dark:bg-violet-500/15 px-1.5 py-0.5 text-violet-700 dark:text-violet-300"
                >
                  已记备注
                </span>
              </div>
              <span
                class="flex shrink-0 items-center gap-0.5 text-[11px] font-medium text-sky-600 dark:text-sky-400 group-hover:translate-x-0.5 transition-transform"
              >
                查看详情
                <ChevronRight class="h-3.5 w-3.5" />
              </span>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>
