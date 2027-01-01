// The password of the page, when gsdv has one: HTTP Basic's ":password" in base64, kept in this browser
// and sent as a cookie, because a page can add no header to a WebSocket or an image.
import { ref } from "vue";

const KEY = "gsdv.auth";
const COOKIE = "gsdv_auth";

/** Whether the server lets this page in: "asking" until it answered, then "in" or "out". */
export const login = ref("asking");

/** Until when this address is locked out after too many wrong passwords, in Unix ms; 0: it is not. */
export const lockedUntil = ref(0);

/**
 * ":password" as base64 of its UTF-8 bytes.
 *
 * Example: "0000" -> "OjAwMDA=".
 */
function token(password) {
  const bytes = new TextEncoder().encode(`:${password}`);
  return btoa(String.fromCharCode(...bytes));
}

/**
 * Sends `value` with every request to this server from now on; other sites' requests go without it.
 *
 * Example: "" -> the cookie is gone.
 */
function carry(value) {
  const age = value ? 60 * 60 * 24 * 365 : 0;
  document.cookie = `${COOKIE}=${value}; path=/; max-age=${age}; SameSite=Strict`;
}

/**
 * Asks the server whether the login carried now is good. A server that is down leaves things as they
 * are: the page reconnects by itself.
 *
 * Example: the password was changed on the desktop -> login "out".
 */
export async function checkLogin() {
  const response = await fetch("/api/workspace").catch(() => null);
  if (response?.status === 401 || response?.status === 429) {
    const seconds = response.status === 429 ? Number(response.headers.get("retry-after")) || 60 : 0;
    lockedUntil.value = seconds ? Date.now() + seconds * 1000 : 0;
    login.value = "out";
  } else if (response?.ok || login.value === "asking") {
    login.value = "in";
  }
  return login.value === "in";
}

/**
 * Starts with the login this browser kept, if any.
 *
 * Example: kept from last week -> the page opens without asking.
 */
export async function startLogin() {
  let kept = "";
  try {
    kept = window.localStorage.getItem(KEY) ?? "";
  } catch (_error) {
    // Without storage the cookie of this browser may still be there.
  }
  if (kept) {
    carry(kept);
  }
  await checkLogin();
}

/**
 * Tries a password and keeps it when it is right.
 *
 * Example: "wrong" -> false, nothing kept.
 */
export async function tryLogin(password) {
  const value = token(password);
  carry(value);
  if (!(await checkLogin())) {
    carry("");
    return false;
  }
  try {
    window.localStorage.setItem(KEY, value);
  } catch (_error) {
    // Without storage the cookie keeps it.
  }
  return true;
}
