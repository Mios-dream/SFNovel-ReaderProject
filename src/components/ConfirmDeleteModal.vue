<script setup lang="ts">
/**
 * 删除本地书籍确认弹窗。
 *
 * 缓存最后一次非空书名，避免 `book` 清空触发退场动画期间文案闪现「《》」。
 */
import { LoaderCircle, Trash2 } from "@lucide/vue";
import { ref, watch } from "vue";
import type { Book } from "../types";
import DialogShell from "./DialogShell.vue";
import UiButton from "./ui/UiButton.vue";

const props = withDefaults(
  defineProps<{
    book?: Book;
    /** 删除请求进行中，禁用关闭与重复提交。 */
    deleting?: boolean;
  }>(),
  { deleting: false },
);
const emit = defineEmits<{ close: []; confirm: [] }>();

const lastBookName = ref("");

watch(
  () => props.book?.name,
  (name) => {
    if (name) lastBookName.value = name;
  },
  { immediate: true },
);

/** 仅在未处于删除请求中时允许关闭弹窗。 */
function close() {
  if (!props.deleting) emit("close");
}
</script>

<template>
  <DialogShell
    :open="Boolean(book)"
    tone="danger"
    title="删除本地内容？"
    :description="`《${book?.name || lastBookName}》的本地文件将被删除，此操作无法撤销。`"
    :close-disabled="deleting"
    @close="close"
  >
    <template #icon><Trash2 :size="20" /></template>
    <template #actions>
      <UiButton variant="ghost" :disabled="deleting" @click="close">
        取消
      </UiButton>
      <UiButton
        variant="danger"
        :disabled="deleting"
        @click="emit('confirm')"
      >
        <LoaderCircle v-if="deleting" class="spin" :size="15" />
        {{ deleting ? "正在删除" : "确认删除" }}
      </UiButton>
    </template>
  </DialogShell>
</template>
