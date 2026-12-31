<script setup lang="ts">
/**
 * 应用全局浮层装配层：统一连接各弹窗组件与对应的 desk 域状态。
 */
import AccountProfileModal from "./AccountProfileModal.vue";
import AuthModal from "./AuthModal.vue";
import ChapterPickerModal from "./ChapterPickerModal.vue";
import ChapterPurchaseModal from "./ChapterPurchaseModal.vue";
import ConfirmDeleteModal from "./ConfirmDeleteModal.vue";
import DownloadQueueModal from "./DownloadQueueModal.vue";
import SettingModal from "./SettingModal.vue";
import SigninModal from "./SigninModal.vue";
import UpdateModal from "./UpdateModal.vue";

import {
  useAuth,
  useJobs,
  useLibrary,
  usePicker,
  useSettings,
  useUpdater,
  useWorkspace,
} from "../desk";
import { pushTicketBook } from "../desk/navigation";
import type { Job } from "../types";
import { formatMonthDay } from "../utils/format";

const auth = useAuth();
const queue = useJobs();
const library = useLibrary();
const picker = usePicker();
const settings = useSettings();
const updater = useUpdater();
const workspace = useWorkspace();

/** 从账号弹窗跳转至月票纪念册并关闭账号弹窗。 */
function openTicketBook() {
  auth.accountOpen.value = false;
  void pushTicketBook();
}

/**
 * 打开已下载任务对应的本地作品详情；未匹配到本地书目时回退打开下载目录。
 *
 * @param job 已完成的下载任务快照。
 */
async function openDownloadedBook(job: Job) {
  queue.queueOpen.value = false;
  const fileSegments = job.file ? job.file.split(/[/\\]+/).filter(Boolean) : [];
  const findBook = () =>
    library.books.value.find((book) => book.name === job.title) ??
    library.books.value.find((book) => fileSegments.includes(book.name));
  let matched = findBook();
  if (!matched) {
    await library.refreshLibrary();
    matched = findBook();
  }
  if (matched && (await library.loadLocalBook(matched.name))) {
    await workspace.navigate("libraryDetail", matched.name);
    return;
  }
  await library.openDownloadDirectory();
}

/** 删除请求未进行时才关闭删除确认弹窗。 */
function closeDeleteModal() {
  if (!library.deletingBook.value) {
    library.confirmBook.value = undefined;
  }
}
</script>

<template>
  <ChapterPickerModal
    :open="picker.chapterModalOpen.value"
    :novel="picker.chapterNovel.value"
    :mode="picker.chapterMode.value"
    :loading="picker.chapterLoading.value"
    :volumes="picker.chapterVolumes.value"
    :audio-chapters="picker.audioChapters.value"
    :comic-chapters="picker.comicChapters.value"
    :selected-ids="picker.selectedChapterIds.value"
    :app-authenticated="auth.auth.value.appAuthenticated"
    :profile="auth.accountProfile.value"
    :profile-loading="auth.accountProfileLoading.value"
    :selected-locked-count="picker.selectedLockedCount.value"
    :selected-required-fire-money="picker.selectedRequiredFireMoney.value"
    :selected-original-fire-money="picker.selectedOriginalFireMoney.value"
    :selected-saved-fire-money="picker.selectedSavedFireMoney.value"
    :purchasing="picker.purchasing.value"
    :submitting="picker.submitting.value"
    :format-date="formatMonthDay"
    @close="picker.closeChapterPicker"
    @update:selected-ids="picker.selectedChapterIds.value = $event"
    @toggle-all="picker.toggleAllChapters"
    @toggle-unlocked="picker.toggleUnlockedChapters"
    @clear-selection="picker.clearSelectedChapters"
    @confirm="picker.confirmChapterDownload"
    @switch-mode="picker.switchChapterMode"
  />
  <ChapterPurchaseModal
    :open="picker.purchaseConfirmOpen.value"
    title="确认购买并下载"
    :book-title="picker.chapterNovel.value?.novelName"
    :chapter-count="picker.selectedLockedCount.value"
    :chapter-title="picker.selectedLockedTitle.value"
    :total-price="picker.selectedRequiredFireMoney.value"
    :origin-total-price="picker.selectedOriginalFireMoney.value"
    :profile="auth.accountProfile.value"
    :profile-loading="auth.accountProfileLoading.value"
    :purchasing="picker.purchasing.value"
    confirm-label="确认购买并下载"
    @close="picker.purchaseConfirmOpen.value = false"
    @confirm="picker.confirmPurchaseAndDownload"
  />
  <DownloadQueueModal
    :open="queue.queueOpen.value"
    :jobs="queue.jobs.value"
    :busy-job-ids="queue.busyJobIds.value"
    @close="queue.queueOpen.value = false"
    @pause="queue.pauseJob"
    @resume="queue.resumeJob"
    @remove="queue.deleteJob"
    @open-book="openDownloadedBook"
  />
  <AuthModal
    :open="auth.credentialsOpen.value"
    :auth="auth.auth.value"
    :initial-tab="auth.credentialsTab.value"
    :busy="auth.loginBusy.value"
    @close="auth.credentialsOpen.value = false"
    @login="auth.login"
    @login-with-cookie="auth.loginWithCookie"
    @copy-credentials="auth.copyCredentials"
    @browser-login="auth.browserLogin"
    @logout-app="auth.logoutApp"
    @logout-web="auth.logoutWeb"
  />
  <AccountProfileModal
    :open="auth.accountOpen.value"
    :auth="auth.auth.value"
    :profile="auth.accountProfile.value"
    :loading="auth.accountProfileLoading.value"
    :error="auth.accountProfileError.value"
    @close="auth.accountOpen.value = false"
    @logout="auth.logout"
    @signin="auth.openSignin"
    @manage-connections="auth.manageConnections"
    @open-ticket-book="openTicketBook"
  />
  <SigninModal
    :open="auth.signinOpen.value"
    @close="auth.signinOpen.value = false"
  />
  <SettingModal
    :open="settings.settingsOpen.value"
    :settings="settings.settings.value"
    :saving="settings.settingsSaving.value"
    :dictionary-size="settings.contentDictionarySize.value"
    :dictionary-updating="settings.contentDictionaryUpdating.value"
    :dictionary-chapter-id="settings.contentDictionaryChapterId.value"
    :current-version="updater.currentVersion.value"
    :update-status="updater.status.value"
    :update-version="updater.info.value?.version"
    :background="settings.backgroundPermissions.value"
    :background-pending="settings.backgroundPending.value"
    @close="settings.settingsOpen.value = false"
    @save="settings.saveSettings"
    @update-dictionary="settings.updateContentDictionary"
    @check-update="updater.checkFromSettings"
    @show-update="updater.showUpdate"
    @open-app-settings="settings.openAppSettings"
    @request-battery-optimization="settings.requestBatteryOptimization"
    @request-notification-permission="settings.requestNotificationPermission"
  />
  <UpdateModal
    :open="updater.modalOpen.value"
    :status="updater.status.value"
    :info="updater.info.value"
    :current-version="updater.currentVersion.value"
    :error="updater.error.value"
    @close="updater.closeModal"
    @retry="updater.checkForUpdate(true)"
    @open-releases="updater.openReleases"
  />
  <ConfirmDeleteModal
    :book="library.confirmBook.value"
    :deleting="library.deletingBook.value"
    @close="closeDeleteModal"
    @confirm="library.confirmDeleteBook"
  />
</template>
