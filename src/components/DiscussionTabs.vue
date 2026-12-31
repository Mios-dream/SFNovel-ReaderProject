<script setup lang="ts">
/**
 * 评论与书评切换页签，遵循 WAI-ARIA tablist 语义并支持左右方向键切换。
 */
import { ref, type ComponentPublicInstance } from "vue";
import type { DiscussionTab } from "../composables/useBookDiscussions";

const TABS: Array<{ value: DiscussionTab; label: string }> = [
  { value: "comments", label: "评论" },
  { value: "reviews", label: "书评" },
];

const props = defineProps<{ modelValue: DiscussionTab }>();
const emit = defineEmits<{ "update:modelValue": [tab: DiscussionTab] }>();
const buttons = ref<HTMLButtonElement[]>([]);

/** 记录页签按钮节点，供方向键切换时移动焦点。 */
function setTabButton(index: number, el: Element | ComponentPublicInstance | null) {
  if (el instanceof HTMLButtonElement) buttons.value[index] = el;
}

/** 响应左右方向键切换激活页签并同步移动焦点。 */
function handleKeydown(event: KeyboardEvent) {
  if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
  event.preventDefault();
  const current = TABS.findIndex((item) => item.value === props.modelValue);
  const offset = event.key === "ArrowRight" ? 1 : -1;
  const next = (current + offset + TABS.length) % TABS.length;
  emit("update:modelValue", TABS[next].value);
  buttons.value[next]?.focus();
}
</script>

<template>
  <div
    class="discussion-tabs"
    role="tablist"
    aria-label="评论类型"
    @keydown="handleKeydown"
  >
    <button
      v-for="(tab, index) in TABS"
      :key="tab.value"
      :ref="(el) => setTabButton(index, el)"
      type="button"
      role="tab"
      :aria-selected="modelValue === tab.value"
      :tabindex="modelValue === tab.value ? 0 : -1"
      :class="{ active: modelValue === tab.value }"
      @click="emit('update:modelValue', tab.value)"
    >
      {{ tab.label }}
    </button>
  </div>
</template>

<style scoped>
.discussion-tabs {
  display: inline-flex;
  gap: 2px;
  padding: 3px;
  border-radius: 11px;
  background: #f4f1eb;
}
.discussion-tabs button {
  min-width: 62px;
  height: 32px;
  padding: 0 14px;
  border: 0;
  border-radius: 8px;
  color: #8a8076;
  background: transparent;
  font: inherit;
  font-size: 13px;
  font-weight: 500;
  transition:
    color 160ms ease,
    background-color 160ms ease,
    box-shadow 160ms ease;
}
.discussion-tabs button.active {
  color: #4d4138;
  background: #fff;
  box-shadow: 0 1px 4px rgba(74, 59, 46, 0.12);
}
.discussion-tabs button:hover:not(.active) {
  color: #62574d;
}
.discussion-tabs button:focus-visible {
  outline: 2px solid var(--brand-9);
  outline-offset: 2px;
}
@media (max-width: 900px) {
  .discussion-tabs {
    gap: 20px;
    padding: 0;
    border-radius: 0;
    background: transparent;
  }
  .discussion-tabs button {
    width: auto;
    min-width: 0;
    height: 36px;
    padding: 0;
    border-radius: 0;
    color: #8d8178;
    background: transparent;
    font-size: 15px;
  }
  .discussion-tabs button.active {
    color: #3f352f;
    background: transparent;
    box-shadow: none;
    font-weight: 600;
  }
}
@media (prefers-reduced-motion: reduce) {
  .discussion-tabs button {
    transition: none;
  }
}
</style>
