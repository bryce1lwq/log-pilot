<script setup lang="ts">
import { X, Trash2, BookOpen } from "lucide-vue-next";
import type { DiagnosisCase } from "../types";

defineProps<{
  open: boolean;
  cases: DiagnosisCase[];
}>();

const emit = defineEmits<{
  (e: "close"): void;
  (e: "delete", caseId: string): void;
}>();
</script>

<template>
  <div
    v-if="open"
    class="fixed inset-0 z-50 flex justify-end bg-slate-950/45 dark:bg-black/60 backdrop-blur-sm"
  >
    <div
      class="flex h-full w-full max-w-lg flex-col border-l border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 shadow-2xl"
    >
      <div
        class="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 px-5 py-3.5"
      >
        <div class="flex items-center gap-2">
          <BookOpen class="h-4 w-4 text-sky-600 dark:text-sky-400" />
          <h3 class="text-sm font-semibold text-slate-900 dark:text-slate-100">
            团队历史排障案例库 ({{ cases.length }})
          </h3>
        </div>
        <button
          class="rounded-lg p-1 text-slate-500 dark:text-slate-400 hover:bg-slate-100 dark:hover:bg-slate-800 hover:text-slate-900 dark:hover:text-slate-100"
          @click="emit('close')"
        >
          <X class="h-4 w-4" />
        </button>
      </div>

      <div class="flex-1 space-y-3 overflow-y-auto p-4">
        <div
          v-if="cases.length === 0"
          class="py-16 text-center text-xs text-slate-500"
        >
          暂无已沉淀案例。完成一次 AI 诊断后点击「沉淀案例」，下次遇到同类异常将自动注入历史经验。
        </div>

        <div
          v-for="item in cases"
          :key="item.id"
          class="rounded-xl border border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/70 p-3.5 text-xs"
        >
          <div class="flex items-start justify-between gap-2">
            <div>
              <p class="font-semibold text-rose-600 dark:text-rose-300">
                {{ item.exceptionType }}
              </p>
              <p class="mt-0.5 font-mono text-[10px] text-slate-500">
                {{ item.fingerprint }} · {{ item.createdAt }}
              </p>
            </div>
            <button
              class="rounded p-1 text-slate-400 dark:text-slate-500 hover:bg-slate-200 dark:hover:bg-slate-800 hover:text-rose-600 dark:hover:text-rose-400"
              title="删除案例"
              @click="emit('delete', item.id)"
            >
              <Trash2 class="h-3.5 w-3.5" />
            </button>
          </div>
          <p class="mt-2 text-slate-700 dark:text-slate-300 line-clamp-3">
            {{ item.rootCause }}
          </p>
          <pre
            v-if="item.verifySql"
            class="mt-2 overflow-x-auto rounded border border-slate-200 dark:border-slate-800 bg-white dark:bg-slate-900 p-2 font-mono text-[10px] text-emerald-700 dark:text-emerald-300"
          >{{ item.verifySql }}</pre>
        </div>
      </div>
    </div>
  </div>
</template>
