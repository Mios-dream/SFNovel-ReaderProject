<script setup lang="ts">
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

defineProps<{ open: boolean; jobs: Job[] }>();
// 弹窗只派发任务操作事件，任务状态由父级 composable 统一更新。
const emit = defineEmits<{
  close: [];
  pause: [job: Job];
  resume: [job: Job];
  remove: [job: Job];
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
          <span :class="['job-status', job.status]"
            ><CheckCircle2 v-if="job.status === 'done'" :size="17" /><X
              v-else-if="job.status === 'error' || job.status === 'cancelled'"
              :size="17" /><LoaderCircle v-else class="spin" :size="17" /></span
          ><strong>{{ job.title }}</strong
          ><button
            v-if="job.status === 'downloading' || job.status === 'queued'"
            class="cancel-button"
            title="暂停下载"
            @click="emit('pause', job)"
          >
            <Pause :size="14" /></button
          ><button
            v-if="job.status === 'paused'"
            class="cancel-button resume-button"
            title="继续下载"
            @click="emit('resume', job)"
          >
            <Play :size="14" /></button
          ><button
            class="cancel-button delete-job-button"
            title="删除任务"
            @click="emit('remove', job)"
          >
            <Trash2 :size="14" />
          </button>
        </div>
        <p>{{ job.message }}</p>
        <div
          v-if="job.status !== 'error' && job.status !== 'cancelled'"
          class="progress"
        >
          <i :style="{ width: `${job.progress}%` }"></i>
        </div>
        <a v-if="job.file" :href="job.file" target="_blank" class="open-file"
          >打开文件 <ChevronRight :size="15"
        /></a>
      </article>
    </div>
  </DialogShell>
</template>

<style scoped>
.queue-empty {
  margin: auto 0;
  color: var(--gray-11);
  font-size: 12px;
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
  width: 23px;
  height: 23px;
  border-radius: 8px;
  color: var(--brand-10);
  background: var(--brand-4);
  place-items: center;
}
.job-status.error,
.job-status.cancelled {
  color: var(--danger-11);
  background: var(--danger-3);
}
.cancel-button {
  display: grid;
  flex: 0 0 auto;
  width: 25px;
  height: 25px;
  border: 0;
  border-radius: 8px;
  color: var(--brand-11);
  background: var(--brand-3);
  place-items: center;
}
.cancel-button:hover {
  color: var(--on-brand);
  background: var(--brand-9);
}
.delete-job-button {
  color: var(--danger-11);
  background: var(--danger-3);
}
.delete-job-button:hover {
  color: #fff;
  background: var(--danger-9);
}
.job p {
  margin: 7px 0;
  color: var(--gray-11);
  font-size: 11px;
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
  transition: width 0.35s;
}
.open-file {
  display: flex;
  align-items: center;
  gap: 2px;
  margin-top: 8px;
  color: var(--brand-10);
  font-size: 11px;
  font-weight: 600;
  text-decoration: none;
}
</style>
