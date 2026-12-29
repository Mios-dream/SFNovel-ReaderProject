<script setup lang="ts">
import AccountProfileModal from "./AccountProfileModal.vue";
import AuthModal from "./AuthModal.vue";
import ChapterPickerModal from "./ChapterPickerModal.vue";
import ChapterPurchaseModal from "./ChapterPurchaseModal.vue";
import ConfirmDeleteModal from "./ConfirmDeleteModal.vue";
import DownloadQueueModal from "./DownloadQueueModal.vue";
import SettingModal from "./SettingModal.vue";
import SigninModal from "./SigninModal.vue";
import UpdateModal from "./UpdateModal.vue";

import { useAuth, useJobs, useLibrary, usePicker, useSettings, useUpdater } from "../desk";
import { pushTicketBook } from "../desk/navigation";
import { formatMonthDay } from "../utils/format";

const auth = useAuth();
const queue = useJobs();
const library = useLibrary();
const picker = usePicker();
const settings = useSettings();
const updater = useUpdater();

function openTicketBook() {
  auth.accountOpen.value = false;
  void pushTicketBook();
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
    @close="queue.queueOpen.value = false"
    @pause="queue.pauseJob"
    @resume="queue.resumeJob"
    @remove="queue.deleteJob"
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
    @logout="auth.logout"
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
    @open-releases="updater.openReleases"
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
    @close="library.confirmBook.value = undefined"
    @confirm="library.confirmDeleteBook"
  />
</template>
