<script setup lang="ts">
/**
 * 应用设置弹窗：编辑下载、字典、桌面/移动端与更新配置，仅在点击保存时提交。
 */
import {
  BatteryCharging,
  BookOpenText,
  Download,
  HardDrive,
  LoaderCircle,
  Monitor,
  RefreshCw,
  RotateCcw,
  Save,
  Settings2,
  Trash2,
  X,
} from "@lucide/vue";
import { computed, reactive, ref, useId, watch } from "vue";
import type { BackgroundPending, UpdateStatus } from "../desk";
import { createDefaultSettings } from "../desk/domains/settings";
import type { AppSettings, BackgroundPermissions } from "../types";
import {
  clearAllCaches,
  clearReadingProgress,
  formatCacheSize,
  getCacheSummary,
} from "../utils/cache";
import { useToast } from "../composables/useToast";
import ModalShell from "./ModalShell.vue";
import SettingSelect from "./SettingSelect.vue";
import IconButton from "./ui/IconButton.vue";
import UiButton from "./ui/UiButton.vue";

const props = defineProps<{
  open: boolean;
  settings: AppSettings;
  saving: boolean;
  dictionarySize: number;
  dictionaryUpdating: boolean;
  dictionaryChapterId: number;
  currentVersion: string;
  updateStatus: UpdateStatus;
  updateVersion?: string;
  background?: BackgroundPermissions;
  backgroundPending: BackgroundPending;
}>();
const emit = defineEmits<{
  close: [];
  save: [settings: AppSettings];
  updateDictionary: [chapterId: number];
  checkUpdate: [];
  showUpdate: [];
  openAppSettings: [];
  requestBatteryOptimization: [];
  requestNotificationPermission: [];
}>();

const titleId = useId();

/** 保存进行中禁止关闭，避免已提交状态与弹窗显示不一致。 */
function close() {
  if (!props.saving) emit("close");
}

/** 深拷贝设置对象，隔离弹窗草稿与外部持久化状态。 */
function cloneSettings(settings: AppSettings): AppSettings {
  return {
    download: { ...settings.download },
    storage: { ...settings.storage },
    desktop: { ...settings.desktop },
    signin: { ...settings.signin },
    updates: { ...settings.updates },
    display: { ...settings.display },
  };
}

// 使用本地草稿编辑，只有提交表单时才将设置发送给后端。
const draft = reactive<AppSettings>(cloneSettings(props.settings));
const dictionaryChapterDraft = ref(props.dictionaryChapterId);
const { showToast } = useToast();
const cacheSummary = ref(getCacheSummary());

function refreshCacheSummary() {
  cacheSummary.value = getCacheSummary();
}

function handleClearReadingProgress() {
  clearReadingProgress();
  refreshCacheSummary();
  showToast("已清除阅读进度缓存");
}

function handleClearAllCaches() {
  clearAllCaches();
  refreshCacheSummary();
  showToast("已清除全部本地缓存");
}
const isAndroid = /Android/i.test(navigator.userAgent);
const isWindows = /Windows/i.test(navigator.userAgent);
const closeActions = [
  { label: "后台运行", value: true },
  { label: "直接退出", value: false },
];
const storageLocations = [
  { label: "内部存储", value: false },
  { label: "外部存储", value: true },
];

watch(
  () => props.settings,
  (settings) => Object.assign(draft, cloneSettings(settings)),
  { deep: true, immediate: true },
);
watch(
  () => props.open,
  (open) => {
    if (!open) return;
    // 每次打开从已保存设置重置草稿，丢弃上次未保存的修改。
    Object.assign(draft, cloneSettings(props.settings));
    dictionaryChapterDraft.value = props.dictionaryChapterId;
    refreshCacheSummary();
  },
  { immediate: true },
);
watch(
  () => props.dictionaryChapterId,
  (chapterId) => {
    dictionaryChapterDraft.value = chapterId;
  },
  { immediate: true },
);

/** 将草稿恢复为默认设置值（不立即保存，需用户确认提交）。 */
function resetDraft() {
  Object.assign(draft, createDefaultSettings());
}

/** 提交整份设置；保存中时阻止重复提交。 */
function submitSettings() {
  if (props.saving) return;
  emit("save", cloneSettings(draft));
}

/** 触发解码字典更新；更新中时阻止重复请求。 */
function submitDictionaryUpdate() {
  if (props.dictionaryUpdating) return;
  emit("updateDictionary", dictionaryChapterDraft.value);
}

function handleUpdateAction() {
  if (props.updateStatus === "available" || props.updateStatus === "error") {
    emit("showUpdate");
    return;
  }
  emit("checkUpdate");
}

/**
 * 权限行的按钮文案。
 *
 * 已授权的行不隐藏按钮，而是禁用并显示「已授权」，这样三行保持同样结构，
 * 用户能直接看出哪一项还缺。自启动没有可查询的状态，按钮始终可点。
 */
function permissionLabel(kind: "battery" | "notification", granted?: boolean) {
  if (granted) return "已授权";
  return props.backgroundPending === kind ? "处理中" : "去开启";
}

function updateHint() {
  switch (props.updateStatus) {
    case "checking":
      return "正在连接 GitHub";
    case "available":
      return `发现新版本 v${props.updateVersion}`;
    case "error":
      return "检查失败，可重试或前往 GitHub";
    default:
      return "";
  }
}

const versionLabel = computed(() =>
  props.currentVersion === "未知" ? "未知" : `v${props.currentVersion}`,
);

function updateActionLabel() {
  switch (props.updateStatus) {
    case "checking":
      return "正在检查";
    case "available":
      return "查看更新";
    case "error":
      return "查看详情";
    default:
      return "检查更新";
  }
}
</script>

<template>
  <ModalShell :open="open" align="sheet" @close="close">
    <section
      class="modal glass settings-modal"
      role="dialog"
      aria-modal="true"
      :aria-labelledby="titleId"
    >
      <header class="settings-header">
        <span class="modal-icon"><Settings2 :size="22" /></span>
        <h2 :id="titleId">设置</h2>
        <IconButton
          class="close-button"
          label="关闭"
          size="sm"
          :disabled="saving"
          @click="close"
        >
          <X :size="16" />
        </IconButton>
      </header>

      <form class="settings-form" @submit.prevent="submitSettings">
        <div class="settings-content">
          <section v-if="isAndroid" class="settings-group">
            <header class="settings-group-header">
              <span class="settings-group-icon"
                ><BatteryCharging :size="16"
              /></span>
              <strong>应用权限</strong>
            </header>

            <div class="setting-row">
              <div class="setting-info">
                <strong>自启动</strong>
                <small>避免系统清理自动化任务</small>
              </div>
              <button
                class="permission-button"
                type="button"
                @click="emit('openAppSettings')"
              >
                打开设置
              </button>
            </div>

            <div class="setting-row">
              <div class="setting-info">
                <strong>电池优化</strong>
                <small>避免系统清理自动化任务</small>
              </div>
              <button
                class="permission-button"
                :class="{ granted: background?.batteryOptimizations }"
                type="button"
                :disabled="
                  backgroundPending === 'battery' ||
                  background?.batteryOptimizations
                "
                @click="emit('requestBatteryOptimization')"
              >
                {{
                  permissionLabel("battery", background?.batteryOptimizations)
                }}
              </button>
            </div>

            <div class="setting-row">
              <div class="setting-info">
                <strong>通知权限</strong>
                <small>完成任务后通知提醒</small>
              </div>
              <button
                class="permission-button"
                :class="{ granted: background?.notifications }"
                type="button"
                :disabled="
                  backgroundPending === 'notification' ||
                  background?.notifications
                "
                @click="emit('requestNotificationPermission')"
              >
                {{ permissionLabel("notification", background?.notifications) }}
              </button>
            </div>
          </section>
          <section class="settings-group">
            <header class="settings-group-header">
              <span class="settings-group-icon"><Download :size="16" /></span>
              <strong>下载</strong>
            </header>

            <div class="setting-row">
              <div class="setting-info">
                <strong>下载请求间隔</strong>
                <small>每次请求之间等待的时间，单位为毫秒</small>
              </div>
              <label class="setting-control">
                <input
                  v-model.number="draft.download.requestIntervalMs"
                  type="number"
                  min="100"
                  max="10000"
                  step="50"
                  required
                />
              </label>
            </div>

            <div class="setting-row">
              <div class="setting-info">
                <strong>并发下载任务</strong>
                <small>同时处理的下载任务数量</small>
              </div>
              <label class="setting-control">
                <input
                  v-model.number="draft.download.maxConcurrentDownloads"
                  type="number"
                  min="1"
                  max="3"
                  step="1"
                  required
                />
              </label>
            </div>

            <div class="setting-row">
              <div class="setting-info">
                <strong>保存 OCR 过程文件</strong>
                <small>用于检查识别问题</small>
              </div>
              <label class="setting-control toggle-control">
                <input
                  v-model="draft.download.ocrProcessFilesEnabled"
                  type="checkbox"
                />
                <span class="toggle" aria-hidden="true"></span>
                <span>{{
                  draft.download.ocrProcessFilesEnabled ? "已启用" : "已关闭"
                }}</span>
              </label>
            </div>
          </section>
          <section class="settings-group dictionary-group">
            <header class="settings-group-header">
              <span class="settings-group-icon"
                ><BookOpenText :size="16"
              /></span>
              <strong>解码字典</strong>
              <small>从网页小说章节构建解码字典</small>
            </header>

            <div class="setting-row">
              <div class="setting-info">
                <strong>公开章节 ID</strong>
                <small>更新字典所需的小说章节 ID</small>
              </div>
              <label class="setting-control">
                <input
                  v-model.number="dictionaryChapterDraft"
                  aria-label="公开章节 ID"
                  type="number"
                  min="1"
                  @keydown.enter.prevent="submitDictionaryUpdate"
                />
              </label>
            </div>

            <div class="setting-row">
              <div class="setting-info">
                <strong>构建字典</strong>
                <small>当前已收录 {{ dictionarySize }} 个字符映射</small>
              </div>
              <UiButton
                class="row-action"
                :disabled="dictionaryUpdating"
                @click="submitDictionaryUpdate"
              >
                <LoaderCircle
                  v-if="dictionaryUpdating"
                  class="spin"
                  :size="16"
                />
                <RefreshCw v-else :size="16" />
                {{ dictionaryUpdating ? "正在比对" : "更新字典" }}
              </UiButton>
            </div>
          </section>
          <section v-if="!isAndroid" class="settings-group">
            <header class="settings-group-header">
              <span class="settings-group-icon"><Monitor :size="16" /></span>
              <strong>桌面端</strong>
            </header>

            <div class="setting-row">
              <div class="setting-info">
                <strong>关闭窗口时</strong>
                <small>{{
                  draft.desktop.closeToTray
                    ? "托盘图标可重新打开窗口"
                    : "关闭窗口将结束进程"
                }}</small>
              </div>
              <div class="setting-control">
                <SettingSelect
                  v-model="draft.desktop.closeToTray"
                  :options="closeActions"
                  label="关闭窗口时"
                />
              </div>
            </div>

            <div v-if="isWindows" class="setting-row">
              <div class="setting-info">
                <strong>开机自启</strong>
              </div>
              <label class="setting-control toggle-control">
                <input v-model="draft.desktop.autostart" type="checkbox" />
                <span class="toggle" aria-hidden="true"></span>
                <span>{{ draft.desktop.autostart ? "已启用" : "已关闭" }}</span>
              </label>
            </div>
          </section>
          <section v-if="isAndroid" class="settings-group">
            <header class="settings-group-header">
              <span class="settings-group-icon"><HardDrive :size="16" /></span>
              <strong>存储</strong>
            </header>

            <div class="setting-row">
              <div class="setting-info">
                <strong>本地存储位置</strong>
                <small>外部存储位于 Download/SF Novel Flow</small>
              </div>
              <div class="setting-control">
                <SettingSelect
                  v-model="draft.storage.useExternalStorage"
                  :options="storageLocations"
                  label="本地存储位置"
                />
              </div>
            </div>
          </section>

          <section v-if="isAndroid" class="settings-group">
            <header class="settings-group-header">
              <span class="settings-group-icon"><Monitor :size="16" /></span>
              <strong>显示</strong>
            </header>

            <div class="setting-row">
              <div class="setting-info">
                <strong>高刷新率</strong>
                <small>是否启用高刷新率（如果可用）</small>
              </div>
              <label class="setting-control toggle-control">
                <input
                  v-model="draft.display.peakRefreshRate"
                  type="checkbox"
                />
                <span class="toggle" aria-hidden="true"></span>
                <span>{{
                  draft.display.peakRefreshRate ? "已启用" : "已关闭"
                }}</span>
              </label>
            </div>
          </section>

          <section class="settings-group">
            <header class="settings-group-header">
              <span class="settings-group-icon"><HardDrive :size="16" /></span>
              <strong>缓存管理</strong>
            </header>

            <div class="setting-row">
              <div class="setting-info">
                <strong>阅读进度</strong>
                <small>已记录 {{ cacheSummary.readingProgressCount }} 本</small>
              </div>
              <UiButton
                class="row-action"
                :disabled="cacheSummary.readingProgressCount === 0"
                @click="handleClearReadingProgress"
              >
                <Trash2 :size="15" />清除
              </UiButton>
            </div>

            <div class="setting-row">
              <div class="setting-info">
                <strong>全部缓存</strong>
                <small
                  >当前占用
                  {{ formatCacheSize(cacheSummary.totalBytes) }}</small
                >
              </div>
              <UiButton
                class="row-action"
                :disabled="cacheSummary.totalBytes === 0"
                @click="handleClearAllCaches"
              >
                <Trash2 :size="15" />清除
              </UiButton>
            </div>
          </section>

          <section class="settings-group update-group">
            <header class="settings-group-header">
              <span class="settings-group-icon"><RefreshCw :size="16" /></span>
              <strong>更新</strong>
            </header>

            <div class="setting-row">
              <div class="setting-info">
                <strong>当前版本</strong>
              </div>
              <span class="version-label">{{ versionLabel }}</span>
            </div>

            <div class="setting-row">
              <div class="setting-info">
                <strong>自动检查更新</strong>
                <small>每次启动时检查 GitHub 最新版本</small>
              </div>
              <label class="setting-control toggle-control">
                <input v-model="draft.updates.autoCheck" type="checkbox" />
                <span class="toggle" aria-hidden="true"></span>
                <span>{{ draft.updates.autoCheck ? "已启用" : "已关闭" }}</span>
              </label>
            </div>

            <div class="setting-row">
              <div class="setting-info">
                <strong>应用更新</strong>
                <small v-if="updateHint()">{{ updateHint() }}</small>
              </div>
              <UiButton
                class="row-action"
                :disabled="updateStatus === 'checking'"
                @click="handleUpdateAction"
              >
                <LoaderCircle
                  v-if="updateStatus === 'checking'"
                  class="spin"
                  :size="16"
                />
                <Download v-else-if="updateStatus === 'available'" :size="16" />
                <RefreshCw v-else :size="16" />
                {{ updateActionLabel() }}
              </UiButton>
            </div>
          </section>
        </div>

        <footer class="settings-actions">
          <button class="reset-button" type="button" @click="resetDraft">
            <RotateCcw :size="16" />重设
          </button>
          <UiButton
            class="save-button"
            variant="primary"
            type="submit"
            :disabled="saving"
          >
            <LoaderCircle v-if="saving" class="spin" :size="17" />
            <Save v-else :size="17" />
            {{ saving ? "正在保存" : "保存" }}
          </UiButton>
        </footer>
      </form>
    </section>
  </ModalShell>
</template>

<style scoped>
.modal {
  position: relative;
  width: min(410px, 100%);
  padding: 28px;
  border-radius: 20px;
  margin: 0;
}
.settings-modal {
  width: min(760px, 100%);
  height: min(680px, calc(100vh - 40px));
  height: min(680px, calc(100dvh - 40px));
  max-height: calc(100vh - 36px);
  max-height: calc(100dvh - 36px);
  display: flex;
  flex-direction: column;
  overflow: hidden;
}
.settings-header {
  display: flex;
  align-items: center;
  gap: 12px;
}
.modal h2 {
  min-width: 0;
  flex: 1 1 auto;
  color: var(--gray-12);
  font-family: KaTongFont, "Microsoft YaHei", sans-serif;
  font-size: 20px;
  margin: 0;
}
.modal-icon {
  display: flex;
  flex: 0 0 auto;
  align-items: center;
  justify-content: center;
  width: 40px;
  height: 40px;
  border-radius: var(--radius-md);
  color: var(--brand-10);
  background: var(--brand-4);
}
.settings-form {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  min-height: 0;
  margin-top: 22px;
}
.settings-content {
  display: flex;
  flex-direction: column;
  gap: 14px;
  min-height: 0;
  overflow-y: auto;
  padding: 2px 0 4px;
  overscroll-behavior: contain;
}
.settings-group {
  padding-bottom: 8px;
  border-radius: 18px;
  background: color-mix(in srgb, var(--gray-1) 66%, transparent);
  box-shadow:
    0 8px 24px rgba(var(--glass-ink), 0.05),
    inset 0 1px 0 var(--glass-border);
}
.settings-group-header {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 13px 16px 5px;
}
.settings-group-icon {
  display: inline-flex;
  flex: 0 0 auto;
  align-items: center;
  justify-content: center;
  width: 30px;
  height: 30px;
  border-radius: 9px;
  color: var(--brand-10);
  background: var(--brand-4);
}
.settings-group-header strong {
  color: var(--gray-12);
  font-size: 15px;
  font-weight: 700;
}
.settings-group-header small {
  min-width: 0;
  margin-left: auto;
  color: var(--gray-11);
  font-size: 12px;
  line-height: 1.4;
  text-align: right;
}
.setting-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 24px;
  min-height: 62px;
  padding: 10px 16px;
}
.setting-info {
  flex: 1 1 auto;
  min-width: 0;
}
.setting-info strong,
.setting-info small {
  display: block;
}
.setting-info strong {
  color: var(--gray-12);
  font-size: 14px;
}
.setting-info small {
  margin-top: 4px;
  color: var(--gray-11);
  font-size: 12px;
}
.update-group .setting-row {
  min-height: 58px;
}
.setting-control {
  display: flex;
  flex: 0 0 auto;
  align-items: center;
  justify-content: flex-end;
  gap: 9px;
  color: var(--gray-11);
  font-size: 12px;
}
.version-label {
  color: var(--gray-11);
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
input {
  width: 130px;
  min-height: 42px;
  border: 1px solid var(--gray-6);
  border-radius: 10px;
  padding: 0 11px;
  color: var(--gray-12);
  background: var(--gray-1);
  outline: none;
  font-size: 16px;
}
input:focus {
  border-color: var(--brand-9);
  box-shadow: 0 0 0 3px var(--brand-4);
}
input[type="checkbox"] {
  position: absolute;
  width: 1px;
  height: 1px;
  opacity: 0;
  pointer-events: none;
}
.toggle-control {
  position: relative;
  cursor: pointer;
}
.toggle {
  position: relative;
  display: inline-flex;
  width: 42px;
  height: 24px;
  border-radius: 99px;
  background: var(--gray-6);
  transition: background 0.2s;
}
.toggle::after {
  position: absolute;
  top: 3px;
  left: 3px;
  width: 18px;
  height: 18px;
  border-radius: 50%;
  background: var(--gray-1);
  box-shadow: 0 1px 4px rgba(var(--glass-ink), 0.2);
  content: "";
  transition: transform 0.2s;
}
.toggle-control input:checked + .toggle {
  background: var(--brand-9);
}
.toggle-control input:checked + .toggle::after {
  transform: translateX(18px);
}
.toggle-control:has(input:focus-visible) .toggle,
.permission-button:focus-visible,
.reset-button:focus-visible {
  outline: 2px solid var(--brand-9);
  outline-offset: 2px;
}
.row-action {
  flex: 0 0 auto;
}
.save-button {
  min-width: 126px;
}
.permission-button {
  flex: 0 0 auto;
  min-width: 82px;
  min-height: 34px;
  border: 1px solid var(--gray-6);
  border-radius: 9px;
  padding: 0 14px;
  color: var(--gray-11);
  background: var(--gray-1);
  font-size: 12px;
  font-weight: 600;
  transition:
    border-color 0.2s,
    color 0.2s,
    background 0.2s;
}
.permission-button:hover:not(:disabled) {
  border-color: var(--brand-7);
  color: var(--brand-11);
  background: var(--brand-2);
}
.permission-button:disabled {
  cursor: default;
}
/* 请求进行中：不可点但仍是待授权状态，压暗表示正在处理。 */
.permission-button:disabled:not(.granted) {
  opacity: 0.6;
}
/* 已授权：保留按钮位置但压成状态标签，避免和可点的按钮看起来一样。 */
.permission-button.granted {
  border-color: transparent;
  color: var(--gray-11);
  background: var(--gray-3);
  font-weight: 500;
}
.settings-actions {
  flex: 0 0 auto;
  display: flex;
  align-items: center;
  justify-content: flex-end;
  gap: 12px;
  margin-top: 12px;
  padding-top: 4px;
}
.reset-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  min-height: 40px;
  border: none;
  border-radius: 10px;
  padding: 0 13px;
  color: var(--gray-11);
  background: var(--gray-1);
  font-size: 12px;
}
.reset-button:hover {
  color: var(--brand-11);
  background: var(--brand-3);
}

@media (max-width: 600px) {
  .settings-modal {
    width: 100%;
    height: auto;
    max-height: calc(75dvh - env(safe-area-inset-top, 0px) - 10px);
    padding: 17px 16px calc(12px + env(safe-area-inset-bottom, 0px));
    border-right: 0;
    border-bottom: 0;
    border-left: 0;
    border-radius: 20px 20px 0 0;
    --glass-lift: 0 -12px 30px -12px rgba(var(--glass-ink), 0.24);
  }
  .settings-header {
    gap: 10px;
  }
  .modal-icon {
    width: 36px;
    height: 36px;
    border-radius: 11px;
  }
  .modal-icon svg {
    width: 18px;
    height: 18px;
  }
  .modal h2 {
    font-size: 20px;
  }
  .settings-form {
    margin-top: 16px;
  }
  .settings-content {
    gap: 12px;
    padding: 2px 0 4px;
    scroll-padding-bottom: 8px;
  }
  .settings-group {
    padding-bottom: 6px;
    border-radius: 15px;
  }
  .settings-group-header {
    align-items: center;
    gap: 8px;
    padding: 11px 12px 3px;
  }
  .settings-group-icon {
    width: 26px;
    height: 26px;
    border-radius: 8px;
  }
  .settings-group-icon svg {
    width: 14px;
    height: 14px;
  }
  .settings-group-header strong {
    font-size: 14px;
  }
  .settings-group-header small {
    font-size: 12px;
    line-height: 1.4;
    text-align: right;
  }
  .setting-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 8px 12px;
    min-height: 0;
    padding: 11px 12px;
  }
  .update-group .setting-row {
    min-height: 0;
  }
  .setting-info strong {
    font-size: 13px;
    line-height: 1.35;
  }
  .setting-info small {
    margin-top: 2px;
    font-size: 12px;
    line-height: 1.45;
  }
  .setting-control {
    width: auto;
    gap: 7px;
    justify-content: flex-end;
    justify-self: end;
    font-size: 12px;
  }
  .setting-control input:not([type="checkbox"]) {
    width: 98px;
    min-height: 38px;
    border-radius: 9px;
    padding: 0 10px;
    font-size: 12px;
  }
  .toggle {
    width: 40px;
    height: 23px;
  }
  .toggle::after {
    width: 17px;
    height: 17px;
  }
  .toggle-control input:checked + .toggle::after {
    transform: translateX(17px);
  }
  .permission-button {
    min-width: 72px;
    min-height: 32px;
    padding: 0 11px;
  }
  .settings-actions {
    gap: 10px;
    margin-top: 13px;
    padding-top: 12px;
  }
  .reset-button {
    flex: 0 0 auto;
    min-width: 76px;
    min-height: 40px;
    padding: 0 14px;
  }
  .save-button {
    flex: 0 0 auto;
    min-width: 96px;
  }
}

@media (prefers-reduced-motion: reduce) {
  .toggle,
  .toggle::after,
  .permission-button {
    transition: none;
  }
}
</style>
