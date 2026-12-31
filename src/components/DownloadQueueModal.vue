<script setup lang="ts">
/**
 * 下载列表弹窗：展示全部下载任务状态，并派发暂停、继续、删除与打开作品事件。
 */
import {
  CheckCircle2,
  ChevronRight,
  CloudDownload,
  LoaderCircle,
  Pause,
  Play,
  Trash2,
  X,
} from "@lucide/vue";
import type { Job } from "../types";
import DialogShell from "./DialogShell.vue";

defineProps<{
  open: boolean;
  jobs: Job[];
  /** 正在执行暂停/继续/删除的任务 ID 集合，用于禁用并发点击。 */
  busyJobIds?: Set<string>;
}>();
const emit = defineEmits<{
  close: [];
  pause: [job: Job];
  resume: [job: Job];
  remove: [job: Job];
  openBook: [job: Job];
}>();
</script>

<template>
  <DialogShell :open="open" width="lg" title="下载列表" @close="emit('close')">
    <div v-if="!jobs.length" class="queue-empty">
      <CloudDownload :size="29" />
      <p>暂无下载任务</p>
    </div>
    <div v-else class="job-list">
      <article v-for="job in jobs" :key="job.id" class="job">
        <div class="job-row">
          <span :class="['job-status', job.status]" aria-hidden="true">
            <CheckCircle2 v-if="job.status === 'done'" :size="17" />
            <X v-else-if="job.status === 'error'" :size="17" />
            <Pause v-else-if="job.status === 'paused'" :size="15" />
            <LoaderCircle v-else class="spin" :size="17" />
          </span>
          <strong>{{ job.title }}</strong>
          <button
            v-if="job.status === 'downloading' || job.status === 'queued'"
            class="action-button"
            type="button"
            title="暂停下载"
            :aria-label="`暂停下载 ${job.title}`"
            :disabled="busyJobIds?.has(job.id)"
            @click="emit('pause', job)"
          >
            <Pause :size="15" />
          </button>
          <button
            v-if="job.status === 'paused'"
            class="action-button"
            type="button"
            title="继续下载"
            :aria-label="`继续下载 ${job.title}`"
            :disabled="busyJobIds?.has(job.id)"
            @click="emit('resume', job)"
          >
            <Play :size="15" />
          </button>
          <button
            class="action-button delete-job-button"
            type="button"
            title="删除任务"
            :aria-label="`删除任务 ${job.title}`"
            :disabled="busyJobIds?.has(job.id)"
            @click="emit('remove', job)"
          >
            <Trash2 :size="15" />
          </button>
        </div>
        <p>{{ job.message }}</p>
        <div v-if="job.status !== 'error'" class="progress">
          <i :style="{ width: `${job.progress}%` }"></i>
        </div>
        <button
          v-if="job.file"
          type="button"
          class="open-file"
          @click="emit('openBook', job)"
        >
          查看作品 <ChevronRight :size="15" />
        </button>
      </article>
    </div>
  </DialogShell>
</template>

<style scoped>
.queue-empty {
  margin: auto 0;
  color: var(--gray-11);
  font-size: 13px;
  text-align: center;
}
.queue-empty svg {
  color: var(--brand-7);
}
.job-list {
  display: grid;
  gap: 13px;
}
.job {
  padding-bottom: 14px;
  border-bottom: 1px solid var(--gray-4);
}
.job-row {
  display: flex;
  align-items: center;
  gap: 8px;
}
.job-row strong {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--gray-12);
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 14px;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.job-status {
  display: grid;
  flex: 0 0 auto;
  width: 26px;
  height: 26px;
  border-radius: 8px;
  color: var(--brand-10);
  background: var(--brand-4);
  place-items: center;
}
.job-status.paused {
  color: var(--gray-11);
  background: var(--gray-3);
}
.job-status.error {
  color: var(--danger-11);
  background: var(--danger-3);
}
.action-button {
  display: grid;
  flex: 0 0 auto;
  width: 36px;
  height: 36px;
  padding: 0;
  border: 0;
  border-radius: 9px;
  color: var(--brand-11);
  background: var(--brand-3);
  place-items: center;
  transition:
    color 150ms ease,
    background-color 150ms ease;
}
.action-button:hover:not(:disabled) {
  color: var(--on-brand);
  background: var(--brand-9);
}
.action-button:focus-visible,
.open-file:focus-visible {
  outline: 2px solid var(--brand-9);
  outline-offset: 2px;
}
.action-button:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}
.delete-job-button {
  color: var(--danger-11);
  background: var(--danger-3);
}
.delete-job-button:hover:not(:disabled) {
  color: #fff;
  background: var(--danger-9);
}
.job p {
  margin: 7px 0;
  color: var(--gray-11);
  font-size: 12px;
}
.progress {
  height: 5px;
  overflow: hidden;
  border-radius: 99px;
  background: var(--gray-4);
}
.progress i {
  display: block;
  height: 100%;
  border-radius: inherit;
  background: var(--brand-9);
  transition: width 250ms ease-out;
}
.open-file {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  min-height: 32px;
  margin-top: 6px;
  padding: 0 2px;
  border: 0;
  border-radius: 6px;
  color: var(--brand-11);
  background: transparent;
  font-size: 12px;
  font-weight: 600;
  transition: color 150ms ease;
}
.open-file:hover {
  color: var(--brand-10);
}

@media (prefers-reduced-motion: reduce) {
  .action-button,
  .progress i,
  .open-file {
    transition: none;
  }
}
</style>
