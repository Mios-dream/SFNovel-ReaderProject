<script setup lang="ts">
/**
 * 作品列表卡片：左侧主体进入详情，右侧独立下载按钮打开对应形态的章节选择器。
 */
import {
  Download,
  FileText,
  Headphones,
  Image as ImageIcon,
} from "@lucide/vue";
import { computed, ref, watch } from "vue";
import type { MediaType, Novel } from "../types";

const props = defineProps<{
  novel: Novel;
  formatDate: (value: string) => string;
}>();

const emit = defineEmits<{
  select: [novel: Novel, mode: MediaType];
  detail: [novel: Novel];
}>();

const coverFailed = ref(false);

/** 作品可下载的内容形态；上游未标注时按小说处理。 */
const bookType = computed<MediaType>(
  () => props.novel.bookshelfType || "novel",
);

const mediaLabel = computed(() =>
  bookType.value === "audio"
    ? "有声"
    : bookType.value === "comic"
      ? "漫画"
      : "文字",
);

const downloadLabel = computed(() =>
  bookType.value === "audio"
    ? `选择有声章节并下载：${props.novel.novelName}`
    : bookType.value === "comic"
      ? `选择漫画章节并下载：${props.novel.novelName}`
      : `选择章节并下载：${props.novel.novelName}`,
);

watch(
  () => props.novel.novelCover,
  () => {
    coverFailed.value = false;
  },
);
</script>

<template>
  <article class="novel-card glass glass-flat">
    <div
      class="novel-card-main"
      role="button"
      tabindex="0"
      :aria-label="`查看作品详情：${novel.novelName}`"
      @click="emit('detail', novel)"
      @keydown.enter="emit('detail', novel)"
      @keydown.space.prevent="emit('detail', novel)"
    >
      <img
        v-if="novel.novelCover && !coverFailed"
        :src="novel.novelCover"
        :alt="`${novel.novelName} 封面`"
        @error="coverFailed = true"
      />
      <div v-else class="novel-cover-placeholder" aria-hidden="true">
        <Headphones v-if="bookType === 'audio'" :size="25" />
        <ImageIcon v-else-if="bookType === 'comic'" :size="25" />
        <FileText v-else :size="25" />
      </div>
      <div class="novel-info">
        <div class="novel-heading">
          <p class="novel-name">{{ novel.novelName }}</p>
          <p class="author">{{ novel.authorName }}</p>
        </div>

        <div>
          <p class="media-type" :class="`media-type-${bookType}`">
            <Headphones v-if="bookType === 'audio'" :size="12" />
            <ImageIcon v-else-if="bookType === 'comic'" :size="12" />
            <FileText v-else :size="12" />
            <span class="media-type-label">{{ mediaLabel }}</span>
          </p>
          <p class="updated">更新于 {{ formatDate(novel.lastUpdateTime) }}</p>
        </div>
      </div>
    </div>
    <div class="novel-actions">
      <button
        type="button"
        class="download-button"
        :class="{
          audio: bookType === 'audio',
          comic: bookType === 'comic',
        }"
        :title="downloadLabel"
        :aria-label="downloadLabel"
        @click="emit('select', novel, bookType)"
      >
        <Headphones v-if="bookType === 'audio'" :size="18" />
        <ImageIcon v-else-if="bookType === 'comic'" :size="18" />
        <Download v-else :size="18" />
      </button>
    </div>
  </article>
</template>

<style scoped>
.novel-card {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 33px;
  align-items: center;
  gap: 12px;
  min-height: 120px;
  padding: 10px;
  border-radius: 15px;
  transition: 0.2s;
}
.novel-card:hover {
  --glass-lift:
    0 20px 34px -14px rgba(137, 76, 55, 0.3),
    0 2px 3px rgba(137, 76, 55, 0.06);
  transform: translateY(-3px);
}
.novel-card-main {
  display: grid;
  grid-template-columns: 70px minmax(0, 1fr);
  align-items: center;
  gap: 12px;
  min-width: 0;
  border-radius: 10px;
  cursor: pointer;
}
.novel-card-main:focus-visible,
.download-button:focus-visible {
  outline: 2px solid var(--theme-color);
  outline-offset: 2px;
}
.novel-card-main img {
  width: 70px;
  height: 96px;
  border-radius: 9px;
  background: #f3d5c5;
  object-fit: cover;
}
.novel-info {
  height: 90%;
  display: flex;
  min-width: 0;
  flex-direction: column;
  justify-content: space-between;
}
.novel-heading {
  display: flex;
  flex-direction: column;
  min-width: 0;
}
.novel-name {
  display: -webkit-box;
  margin: 0;
  overflow: hidden;
  color: #63413b;
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 15px;
  font-weight: 700;
  line-height: 1.45;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}
.author {
  margin: 0;
  overflow: hidden;
  color: #9a7166;
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.updated {
  margin: 0;
  color: #bd978a;
  font-size: 11px;
}
.media-type {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin: 0 0 4px;
  font-size: 11px;
}
.media-type-novel {
  color: #a66d59;
}
.media-type-audio {
  color: #a6535c;
}
.media-type-comic {
  color: #735383;
}
.novel-actions {
  display: grid;
  gap: 7px;
}
.download-button {
  display: grid;
  width: 33px;
  height: 33px;
  padding: 0;
  border: 0;
  border-radius: 10px;
  color: var(--brand-10);
  background: var(--brand-4);
  place-items: center;
  transition: 0.2s;
}
.download-button.audio {
  color: #a6535c;
  background: #fdf1f0;
}
.download-button.comic {
  color: #735383;
  background: #f4eef8;
}
.download-button:hover {
  color: var(--on-brand);
  background: var(--brand-9);
  transform: rotate(-7deg);
}
.download-button.audio:hover {
  background: #934149;
}
.download-button.comic:hover {
  background: #8b6a9b;
}
.novel-cover-placeholder {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 70px;
  height: 96px;
  border-radius: 9px;
  color: #a66d59;
  background: var(--brand-4);
}
@media (prefers-reduced-motion: reduce) {
  .novel-card,
  .download-button {
    transition: none;
  }
  .novel-card:hover,
  .download-button:hover {
    transform: none;
  }
}
</style>
