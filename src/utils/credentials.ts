/**
 * 登录凭据的序列化、解析与会话类型判定。
 *
 * 判定规则与 Rust 后端 `cookie::has_cookie_name` 保持完全一致：按 `;` 分段并取
 * 首个 `=` 切分键值，拒绝空值、空白、控制字符及非可见 ASCII，避免前后端对非法
 * Cookie 的识别结果漂移。
 */
import type { CredentialKind, LoginCredentials } from "../types";

/** 判断 Cookie 值是否仅由可见 ASCII 组成且不含分号，防止非法字符绕过预检。 */
function isValidCookieValue(value: string): boolean {
  if (!value) return false;
  for (let index = 0; index < value.length; index += 1) {
    const code = value.charCodeAt(index);
    if (code <= 0x20 || code >= 0x7f || code === 0x3b) return false;
  }
  return true;
}

/**
 * 检查 Cookie 请求头中是否存在精确同名且取值合法的会话键。
 *
 * @param cookie 原始 Cookie 字符串。
 * @param name 精确匹配的键名（如 `session_APP` 或 `session_PC`）。
 * @returns 存在合法条目时返回 `true`。
 */
function hasCookieName(cookie: string, name: string): boolean {
  for (const part of cookie.split(";")) {
    const separator = part.indexOf("=");
    if (separator < 0) continue;
    const candidate = part.slice(0, separator).trim();
    const value = part.slice(separator + 1).trim();
    if (candidate === name && isValidCookieValue(value)) return true;
  }
  return false;
}

/**
 * 把凭据序列化成一段 JSON。
 *
 * 只带 Cookie 与设备编号，不带类型：接收方看 Cookie 里有没有 `session_APP` 或
 * `session_PC` 就知道该写回哪一侧，省得两个地方各存一份类型、还可能对不上。
 *
 * @param credentials 导出的登录凭据。
 * @returns 格式化后的 JSON 文本。
 */
export function formatLoginCredentials(credentials: LoginCredentials): string {
  return JSON.stringify(
    {
      cookie: credentials.cookie,
      ...(credentials.deviceId ? { deviceId: credentials.deviceId } : {}),
    },
    null,
    2,
  );
}

/**
 * 解析本应用导出的凭据 JSON。
 *
 * @param text 用户粘贴的原始文本。
 * @returns 提取出的 `cookie` 与 `deviceId`；格式非法时返回空串字段。
 */
export function parseLoginCredentials(text: string): LoginCredentials {
  let payload: unknown;
  try {
    payload = JSON.parse(text);
  } catch {
    return { cookie: "", deviceId: "" };
  }
  if (!payload || typeof payload !== "object" || Array.isArray(payload)) {
    return { cookie: "", deviceId: "" };
  }
  const record = payload as Record<string, unknown>;
  const cookie = typeof record.cookie === "string" ? record.cookie.trim() : "";
  const deviceId =
    typeof record.deviceId === "string" ? record.deviceId.trim() : "";
  return { cookie, deviceId };
}

/**
 * 按 Cookie 里的会话键判断凭据类型。
 *
 * 与后端判定顺序一致：先认 `session_APP`。App 导出的 Cookie 是完整的，可能同时
 * 带 `session_PC`，这时它就是 App 会话。
 *
 * @param cookie 待检查的 Cookie 请求头字符串。
 * @returns `"app"` 或 `"web"`；两者均缺失或取值非法时返回 `undefined`。
 */
export function credentialKind(cookie: string): CredentialKind | undefined {
  if (hasCookieName(cookie, "session_APP")) return "app";
  if (hasCookieName(cookie, "session_PC")) return "web";
  return undefined;
}
