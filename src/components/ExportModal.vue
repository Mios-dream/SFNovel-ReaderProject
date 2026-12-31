<script setup lang="ts">
/**
 * 本地作品导出弹窗：按当前作品内容形态提供对应导出格式，并在导出中展示加载反馈。
 */
import {
  Download,
  FileArchive,
  FileDown,
  FileText,
  Headphones,
  Images,
  LoaderCircle,
} from "@lucide/vue";
import type { ExportFormat, MediaType } from "../types";
import DialogShell from "./DialogShell.vue";

const props = defineProps<{
  open: boolean;
  media: MediaType;
  textChapterCount: number;
  audioChapterCount: number;
  comicChapterCount: number;
  exporting?: ExportFormat;
}>();
const emit = defineEmits<{
  close: [];
  export: [format: ExportFormat];
}>();

/** 返回弹窗标题中使用的作品类型中文名。 */
function title(media: MediaType) {
  return media === "novel" ? "小说" : media === "audio" ? "有声" : "漫画";
}

/** 格式化导出项右侧的状态文案。 */
function optionCountLabel(format: ExportFormat, count: number) {
  return props.exporting === format ? "正在导出" : `${count} 章`;
}
</script>

<template>
  <DialogShell
    :open="props.open"
    width="md"
    :title="`导出${title(props.media)}`"
    :close-disabled="Boolean(props.exporting)"
    @close="emit('close')"
  >
    <template #icon><Download :size="20" /></template>
    <div class="export-options">
      <template v-if="props.media === 'novel'">
        <button
          type="button"
          class="export-option"
          :class="{ busy: props.exporting === 'epub' }"
          :disabled="!props.textChapterCount || Boolean(props.exporting)"
          @click="emit('export', 'epub')"
        >
          <span class="option-icon">
            <LoaderCircle
              v-if="props.exporting === 'epub'"
              class="spin"
              :size="20"
            />
            <FileDown v-else :size="20" />
          </span>
          <span class="option-copy">
            <strong>EPUB</strong><small>适合阅读器导入</small>
          </span>
          <span class="option-count">{{
            optionCountLabel("epub", props.textChapterCount)
          }}</span>
        </button>
        <button
          type="button"
          class="export-option"
          :class="{ busy: props.exporting === 'markdown' }"
          :disabled="!props.textChapterCount || Boolean(props.exporting)"
          @click="emit('export', 'markdown')"
        >
          <span class="option-icon">
            <LoaderCircle
              v-if="props.exporting === 'markdown'"
              class="spin"
              :size="20"
            />
            <FileArchive v-else :size="20" />
          </span>
          <span class="option-copy">
            <strong>Markdown ZIP</strong><small>包含正文和本地图片</small>
          </span>
          <span class="option-count">{{
            optionCountLabel("markdown", props.textChapterCount)
          }}</span>
        </button>
        <button
          type="button"
          class="export-option"
          :class="{ busy: props.exporting === 'txt' }"
          :disabled="!props.textChapterCount || Boolean(props.exporting)"
          @click="emit('export', 'txt')"
        >
          <span class="option-icon">
            <LoaderCircle
              v-if="props.exporting === 'txt'"
              class="spin"
              :size="20"
            />
            <FileText v-else :size="20" />
          </span>
          <span class="option-copy">
            <strong>TXT</strong><small>纯文本格式</small>
          </span>
          <span class="option-count">{{
            optionCountLabel("txt", props.textChapterCount)
          }}</span>
        </button>
      </template>
      <button
        v-else-if="props.media === 'audio'"
        type="button"
        class="export-option"
        :class="{ busy: props.exporting === 'audio' }"
        :disabled="!props.audioChapterCount || Boolean(props.exporting)"
        @click="emit('export', 'audio')"
      >
        <span class="option-icon audio-icon">
          <LoaderCircle
            v-if="props.exporting === 'audio'"
            class="spin"
            :size="20"
          />
          <Headphones v-else :size="20" />
        </span>
        <span class="option-copy">
          <strong>有声 ZIP</strong><small>包含音频和播放列表</small>
        </span>
        <span class="option-count">{{
          optionCountLabel("audio", props.audioChapterCount)
        }}</span>
      </button>
      <button
        v-else
        type="button"
        class="export-option"
        :class="{ busy: props.exporting === 'comic' }"
        :disabled="!props.comicChapterCount || Boolean(props.exporting)"
        @click="emit('export', 'comic')"
      >
        <span class="option-icon comic-icon">
          <LoaderCircle
            v-if="props.exporting === 'comic'"
            class="spin"
            :size="20"
          />
          <Images v-else :size="20" />
        </span>
        <span class="option-copy">
          <strong>漫画 ZIP</strong><small>包含已下载漫画页面</small>
        </span>
        <span class="option-count">{{
          optionCountLabel("comic", props.comicChapterCount)
        }}</span>
      </button>
    </div>
  </DialogShell>
</template>

<style scoped>
.export-options {
  display: grid;
  gap: 8px;
}
.export-option {
  display: grid;
  grid-template-columns: 38px minmax(0, 1fr) auto;
  align-items: center;
  gap: 10px;
  width: 100%;
  min-height: 64px;
  padding: 9px 11px;
  border: 1px solid var(--gray-5);
  border-radius: 10px;
  color: var(--gray-12);
  background: color-mix(in srgb, var(--gray-2) 82%, transparent);
  text-align: left;
  transition:
    border-color 150ms ease,
    background-color 150ms ease;
}
.export-option:hover:not(:disabled) {
  border-color: var(--brand-9);
  background: var(--brand-3);
}
.export-option:focus-visible {
  outline: 2px solid var(--brand-9);
  outline-offset: 2px;
}
.export-option:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}
.export-option.busy:disabled {
  border-color: var(--brand-7);
  background: var(--brand-2);
  opacity: 0.9;
}
.option-icon {
  display: grid;
  width: 36px;
  height: 36px;
  border-radius: 9px;
  color: var(--brand-10);
  background: var(--brand-4);
  place-items: center;
}
.audio-icon {
  color: #a6535c;
  background: #fdf1f0;
}
.comic-icon {
  color: #735383;
  background: #f4eef8;
}
.option-copy {
  display: grid;
  min-width: 0;
  gap: 3px;
}
.option-copy strong {
  overflow: hidden;
  font-size: 13px;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.option-copy small,
.option-count {
  color: var(--gray-11);
  font-size: 11px;
}
.option-count {
  white-space: nowrap;
}
@media (prefers-reduced-motion: reduce) {
  .export-option {
    transition: none;
  }
}
</style>
