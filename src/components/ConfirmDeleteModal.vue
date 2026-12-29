<script setup lang="ts">
import { Trash2 } from "@lucide/vue";
import type { Book } from "../types";
import DialogShell from "./DialogShell.vue";
import UiButton from "./ui/UiButton.vue";

defineProps<{ book?: Book }>();
const emit = defineEmits<{ close: []; confirm: [] }>();
</script>

<template>
  <DialogShell
    :open="Boolean(book)"
    tone="danger"
    title="删除本地内容？"
    :description="`《${book?.name ?? ''}》的本地文件将被删除，此操作无法撤销。`"
    @close="emit('close')"
  >
    <template #icon><Trash2 :size="20" /></template>
    <template #actions>
      <UiButton variant="ghost" @click="emit('close')">取消</UiButton>
      <UiButton variant="danger" @click="emit('confirm')">确认删除</UiButton>
    </template>
  </DialogShell>
</template>
