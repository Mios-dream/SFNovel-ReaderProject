/**
 * 前端应用入口。
 *
 * 挂载 Vue 根组件与路由，并集中捕获未处理的组件错误、路由错误和全局异常，
 * 统一经 `reportError` 记录日志并提示用户。
 */
import { createApp } from "vue";
import App from "./App.vue";
import { reportError } from "./composables/useToast";
import { router } from "./router";
import "./styles.css";

const app = createApp(App);

app.config.errorHandler = (error) => {
  reportError(error, "页面出现异常，请稍后重试");
};

router.onError((error) => {
  reportError(error, "页面切换失败，请稍后重试");
});

window.addEventListener("error", (event) => {
  if (!(event instanceof ErrorEvent)) return;
  // 浏览器 ResizeObserver 良性重排告警不影响功能，忽略以避免误弹错误提示。
  if (/^ResizeObserver loop\b/.test(event.message)) return;
  if (event.error || event.message) {
    reportError(event.error || event.message, "应用运行异常，请稍后重试");
  }
});

window.addEventListener("unhandledrejection", (event) => {
  event.preventDefault();
  reportError(event.reason, "异步操作失败，请稍后重试");
});

app.use(router).mount("#app");
