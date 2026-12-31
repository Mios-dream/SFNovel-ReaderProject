<script setup lang="ts">
/**
 * 应用更新弹窗：展示检查中、发现新版本与错误重试状态。
 *
 * 缓存最后一次非 `idle` 状态，避免关闭退场动画期间内容跳回默认「应用更新」。
 */
import {
  CircleAlert,
  Download,
  ExternalLink,
  LoaderCircle,
  RotateCw,
} from "@lucide/vue";
import { computed, ref, watch } from "vue";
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

const cachedStatus = ref<UpdateStatus>(props.status);
const cachedInfo = ref<UpdateInfo | undefined>(props.info);
const cachedError = ref(props.error);

watch(
  () => [props.open, props.status, props.info, props.error] as const,
  ([open, status, info, error]) => {
    if (!open && status === "idle") return;
    if (status !== "idle") {
      cachedStatus.value = status;
      cachedInfo.value = info;
      cachedError.value = error;
    } else if (open) {
      cachedStatus.value = status;
      cachedInfo.value = info;
      cachedError.value = error;
    }
  },
  { immediate: true },
);

const displayStatus = computed(() =>
  props.status === "idle" && !props.open ? cachedStatus.value : props.status,
);
const displayInfo = computed(() =>
  props.status === "idle" && !props.open ? cachedInfo.value : props.info,
);
const displayError = computed(() =>
  props.status === "idle" && !props.open ? cachedError.value : props.error,
);

const title = computed(() => {
  switch (displayStatus.value) {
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
  if (displayStatus.value === "checking") return "正在从 GitHub 获取最新版本";
  if (displayStatus.value === "error") return displayError.value;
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
    :tone="displayStatus === 'error' ? 'danger' : 'default'"
    align="sheet"
    @close="emit('close')"
  >
    <template #icon>
      <CircleAlert v-if="displayStatus === 'error'" :size="20" />
      <LoaderCircle
        v-else-if="displayStatus === 'checking'"
        class="spin"
        :size="20"
      />
      <Download v-else :size="20" />
    </template>

    <template v-if="displayInfo && displayStatus === 'available'" #header>
      <p class="version-chip">
        {{ versionLabel }}<span aria-hidden="true">→</span>v{{
          displayInfo.version
        }}
      </p>
    </template>

    <div
      v-if="displayStatus === 'available' && displayInfo?.notes"
      class="release-notes"
    >
      {{ displayInfo.notes }}
    </div>

    <template v-if="displayStatus === 'available'" #actions>
      <UiButton variant="ghost" @click="emit('close')">稍后</UiButton>
      <UiButton variant="primary" @click="emit('openReleases')">
        <ExternalLink :size="16" />前往下载
      </UiButton>
    </template>

    <template v-else-if="displayStatus === 'error'" #actions>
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
