<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from "vue";
import { Check, ChevronDown, Loader2, RefreshCw } from "lucide-vue-next";

const props = withDefaults(
  defineProps<{
    modelValue: string;
    options: string[];
    loading?: boolean;
    sourceLabel?: string;
    placeholder?: string;
    errorHint?: string | null;
  }>(),
  {
    loading: false,
    sourceLabel: "可选模型",
    placeholder: "选择或输入模型名称",
    errorHint: null,
  }
);

const emit = defineEmits<{
  (e: "update:modelValue", value: string): void;
  (e: "refresh"): void;
}>();

const open = ref(false);
const isFiltering = ref(false);
const activeIndex = ref(-1);

const triggerRef = ref<HTMLElement | null>(null);
const inputRef = ref<HTMLInputElement | null>(null);
const menuRef = ref<HTMLElement | null>(null);

const menuStyle = ref<Record<string, string>>({});

const normalizedOptions = computed(() => {
  const seen = new Set<string>();
  const list: string[] = [];
  for (const item of props.options) {
    const trimmed = item.trim();
    if (trimmed && !seen.has(trimmed)) {
      seen.add(trimmed);
      list.push(trimmed);
    }
  }
  const current = props.modelValue.trim();
  if (current && !seen.has(current)) {
    list.unshift(current);
  }
  return list;
});

const filteredOptions = computed(() => {
  if (!isFiltering.value) {
    return normalizedOptions.value;
  }
  const q = props.modelValue.trim().toLowerCase();
  if (!q) {
    return normalizedOptions.value;
  }
  return normalizedOptions.value.filter((item) =>
    item.toLowerCase().includes(q)
  );
});

const hasExactMatch = computed(() => {
  const current = props.modelValue.trim();
  if (!current) return true;
  return normalizedOptions.value.includes(current);
});

function updatePosition() {
  const el = triggerRef.value;
  if (!el) return;
  const rect = el.getBoundingClientRect();
  const spaceBelow = window.innerHeight - rect.bottom;
  const spaceAbove = rect.top;
  const openUpward = spaceBelow < 240 && spaceAbove > spaceBelow;

  const base: Record<string, string> = {
    position: "fixed",
    left: `${rect.left}px`,
    width: `${Math.max(rect.width, 240)}px`,
    zIndex: "70",
  };

  if (openUpward) {
    base.bottom = `${window.innerHeight - rect.top + 6}px`;
  } else {
    base.top = `${rect.bottom + 6}px`;
  }

  menuStyle.value = base;
}

function openDropdown() {
  if (!open.value) {
    open.value = true;
    isFiltering.value = false;
    activeIndex.value = filteredOptions.value.indexOf(props.modelValue.trim());
    nextTick(() => {
      updatePosition();
      scrollSelectedIntoView();
    });
  }
}

function closeDropdown() {
  open.value = false;
  isFiltering.value = false;
  activeIndex.value = -1;
}

function toggleDropdown() {
  if (open.value) {
    closeDropdown();
  } else {
    openDropdown();
    inputRef.value?.focus();
  }
}

function scrollSelectedIntoView() {
  const menu = menuRef.value;
  if (!menu) return;
  const selected = menu.querySelector<HTMLElement>("[data-selected='true']");
  if (selected) {
    selected.scrollIntoView({ block: "nearest" });
  }
}

function handleInput(e: Event) {
  const val = (e.target as HTMLInputElement).value;
  emit("update:modelValue", val);
  isFiltering.value = true;
  if (!open.value) {
    open.value = true;
    nextTick(updatePosition);
  }
  activeIndex.value = filteredOptions.value.length > 0 ? 0 : -1;
}

function selectOption(model: string) {
  emit("update:modelValue", model);
  closeDropdown();
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === "ArrowDown") {
    e.preventDefault();
    if (!open.value) {
      openDropdown();
      return;
    }
    if (filteredOptions.value.length > 0) {
      activeIndex.value =
        (activeIndex.value + 1) % filteredOptions.value.length;
    }
  } else if (e.key === "ArrowUp") {
    e.preventDefault();
    if (!open.value) {
      openDropdown();
      return;
    }
    if (filteredOptions.value.length > 0) {
      activeIndex.value =
        activeIndex.value <= 0
          ? filteredOptions.value.length - 1
          : activeIndex.value - 1;
    }
  } else if (e.key === "Enter") {
    if (open.value) {
      e.preventDefault();
      if (
        activeIndex.value >= 0 &&
        activeIndex.value < filteredOptions.value.length
      ) {
        selectOption(filteredOptions.value[activeIndex.value]);
      } else {
        closeDropdown();
      }
    }
  } else if (e.key === "Escape") {
    if (open.value) {
      e.preventDefault();
      closeDropdown();
    }
  }
}

function handleOutsideMouseDown(e: MouseEvent) {
  if (!open.value) return;
  const target = e.target as Node;
  if (
    triggerRef.value?.contains(target) ||
    menuRef.value?.contains(target)
  ) {
    return;
  }
  closeDropdown();
}

function handleViewportChange() {
  if (open.value) {
    updatePosition();
  }
}

watch(
  () => props.options,
  () => {
    if (open.value) {
      nextTick(updatePosition);
    }
  }
);

onMounted(() => {
  document.addEventListener("mousedown", handleOutsideMouseDown);
  window.addEventListener("resize", handleViewportChange);
  window.addEventListener("scroll", handleViewportChange, true);
});

onBeforeUnmount(() => {
  document.removeEventListener("mousedown", handleOutsideMouseDown);
  window.removeEventListener("resize", handleViewportChange);
  window.removeEventListener("scroll", handleViewportChange, true);
});
</script>

<template>
  <div ref="triggerRef" class="relative">
    <div
      class="flex items-center rounded-lg border bg-white dark:bg-slate-950 transition-colors"
      :class="
        open
          ? 'border-sky-500 ring-1 ring-sky-500/30'
          : 'border-slate-300 dark:border-slate-700 hover:border-slate-400 dark:hover:border-slate-600'
      "
    >
      <input
        ref="inputRef"
        :value="modelValue"
        type="text"
        :placeholder="placeholder"
        autocomplete="off"
        spellcheck="false"
        class="w-full min-w-0 bg-transparent px-3 py-2 text-sm text-slate-900 dark:text-slate-100 placeholder-slate-400 dark:placeholder-slate-500 focus:outline-none"
        @focus="openDropdown"
        @input="handleInput"
        @keydown="handleKeydown"
      />
      <button
        type="button"
        title="展开模型列表"
        class="flex shrink-0 items-center justify-center px-2.5 py-2 text-slate-500 dark:text-slate-400 hover:text-slate-800 dark:hover:text-slate-200"
        @mousedown.prevent="toggleDropdown"
      >
        <Loader2 v-if="loading" class="h-3.5 w-3.5 animate-spin text-sky-500 dark:text-sky-400" />
        <ChevronDown
          v-else
          class="h-4 w-4 transition-transform duration-150"
          :class="open ? 'rotate-180 text-sky-500 dark:text-sky-400' : ''"
        />
      </button>
    </div>

    <Teleport to="body">
      <div
        v-if="open"
        ref="menuRef"
        :style="menuStyle"
        class="overflow-hidden rounded-xl border border-slate-200 dark:border-slate-700 bg-white dark:bg-slate-900 shadow-2xl"
      >
        <div
          class="flex items-center justify-between border-b border-slate-200 dark:border-slate-800 bg-slate-50 dark:bg-slate-950/70 px-3 py-1.5 text-[11px]"
        >
          <span class="truncate text-slate-500 dark:text-slate-400">
            {{ sourceLabel }} ({{ filteredOptions.length }})
          </span>
          <button
            type="button"
            :disabled="loading"
            class="flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 text-sky-600 dark:text-sky-300 hover:bg-slate-200/70 dark:hover:bg-slate-800 disabled:opacity-50"
            @mousedown.prevent="emit('refresh')"
          >
            <RefreshCw class="h-3 w-3" :class="loading ? 'animate-spin' : ''" />
            {{ loading ? "拉取中" : "拉取模型" }}
          </button>
        </div>

        <div
          v-if="errorHint"
          class="border-b border-amber-500/20 bg-amber-50 dark:bg-amber-500/10 px-3 py-1.5 text-[11px] text-amber-800 dark:text-amber-200/90"
        >
          {{ errorHint }}
        </div>

        <div class="max-h-56 overflow-y-auto p-1">
          <button
            v-for="(item, idx) in filteredOptions"
            :key="item"
            type="button"
            :data-selected="item === modelValue.trim()"
            class="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left font-mono text-xs transition-colors"
            :class="[
              item === modelValue.trim()
                ? 'bg-sky-50 text-sky-700 dark:bg-sky-500/15 dark:text-sky-200'
                : idx === activeIndex
                  ? 'bg-slate-100 text-slate-900 dark:bg-slate-800 dark:text-slate-100'
                  : 'text-slate-700 dark:text-slate-300 hover:bg-slate-100 dark:hover:bg-slate-800/80 hover:text-slate-900 dark:hover:text-slate-100',
            ]"
            @mouseenter="activeIndex = idx"
            @mousedown.prevent="selectOption(item)"
          >
            <span class="truncate">{{ item }}</span>
            <Check
              v-if="item === modelValue.trim()"
              class="h-3.5 w-3.5 shrink-0 text-sky-600 dark:text-sky-400"
            />
          </button>

          <button
            v-if="modelValue.trim() && !hasExactMatch"
            type="button"
            class="mt-0.5 flex w-full items-center justify-between gap-2 rounded-lg border border-dashed border-slate-300 dark:border-slate-700 px-2.5 py-1.5 text-left text-xs text-slate-700 dark:text-slate-300 hover:border-sky-500/50 hover:bg-slate-100 dark:hover:bg-slate-800/70"
            @mousedown.prevent="selectOption(modelValue.trim())"
          >
            <span class="truncate">
              使用自定义模型：
              <span class="font-mono text-sky-600 dark:text-sky-300">{{ modelValue.trim() }}</span>
            </span>
          </button>

          <div
            v-if="filteredOptions.length === 0 && !modelValue.trim()"
            class="px-3 py-4 text-center text-xs text-slate-500"
          >
            暂无可选模型，可手动输入或点击右上角「拉取模型」
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>
