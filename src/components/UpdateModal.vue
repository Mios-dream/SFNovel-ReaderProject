<script setup lang="ts">
import {
  CircleAlert,
  Download,
  ExternalLink,
  LoaderCircle,
  RotateCw,
} from "@lucide/vue";
import { computed } from "vue";
import type { UpdateInfo, UpdateStatus } from "../desk";
import DialogShell from "./DialogShell.vue";
import UiButton from "./ui/UiButton.vue";

const props = defineProps<{
  open: boolean;
  status: UpdateStatus;
  info?: UpdateInfo;
  currentVersion: string;
  error: string;
}>();
const emit = defineEmits<{
  close: [];
  retry: [];
  openReleases: [];
}>();

const title = computed(() => {
  switch (props.status) {
    case "checking":
      return "正在检查更新";
    case "available":
      return "发现新版本";
    case "error":
      return "检查更新失败";
    default:
      return "应用更新";
  }
});

const description = computed(() => {
  if (props.status === "checking") return "正在从 GitHub 获取最新版本";
  if (props.status === "error") return props.error;
  return undefined;
});

const versionLabel = computed(() =>
  props.currentVersion === "未知" ? "未知" : `v${props.currentVersion}`,
);
</script>

<template>
  <DialogShell
    :open="open"
    :title="title"
    :description="description"
    :tone="status === 'error' ? 'danger' : 'default'"
    align="sheet"
    @close="emit('close')"
  >
    <template #icon>
      <CircleAlert v-if="status === 'error'" :size="20" />
      <LoaderCircle v-else-if="status === 'checking'" class="spin" :size="20" />
      <Download v-else :size="20" />
    </template>

    <template v-if="info && status === 'available'" #header>
      <p class="version-chip">
        {{ versionLabel }}<span aria-hidden="true">→</span>v{{ info.version }}
      </p>
    </template>

    <div v-if="status === 'available' && info?.notes" class="release-notes">
      {{ info.notes }}
    </div>

    <template v-if="status === 'available'" #actions>
      <UiButton variant="ghost" @click="emit('close')">稍后</UiButton>
      <UiButton variant="primary" @click="emit('openReleases')">
        <ExternalLink :size="16" />前往下载
      </UiButton>
    </template>

    <template v-else-if="status === 'error'" #actions>
      <UiButton variant="secondary" @click="emit('retry')">
        <RotateCw :size="16" />重试
      </UiButton>
      <UiButton variant="primary" @click="emit('openReleases')">
        <ExternalLink :size="16" />打开 Releases
      </UiButton>
    </template>
  </DialogShell>
</template>

<style scoped>
.version-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin: 10px 0 0;
  padding: 4px 10px;
  border-radius: 999px;
  color: var(--brand-11);
  background: var(--brand-3);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.release-notes {
  padding: 14px 16px;
  border-radius: var(--radius-md);
  color: var(--gray-11);
  background: rgba(255, 255, 255, 0.6);
  box-shadow: inset 0 0 0 1px var(--gray-4);
  font-size: 12px;
  line-height: 1.75;
  text-align: left;
  white-space: pre-line;
}
</style>
