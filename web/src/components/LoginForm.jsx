import { defineComponent, onUnmounted, ref } from "vue";
import { lockedUntil, tryLogin } from "../auth.js";
import { t } from "../i18n.js";

/**
 * Asks for the password of the page; the right one opens it and is kept in this browser.
 *
 * Example: a wrong one -> the form stays and says so; too many -> it says how long to wait.
 */
export default defineComponent({
  name: "LoginForm",
  setup() {
    const password = ref("");
    const wrong = ref(false);
    const busy = ref(false);
    const now = ref(Date.now());
    const clock = window.setInterval(() => (now.value = Date.now()), 1000);
    onUnmounted(() => window.clearInterval(clock));

    /** What went wrong, in words; "" for nothing. Example: locked for 9:30 -> "… 570 …". */
    function trouble() {
      const seconds = Math.ceil((lockedUntil.value - now.value) / 1000);
      if (seconds > 0) {
        return t("Too many wrong passwords. Try again in {seconds} s.", { seconds });
      }
      return wrong.value ? t("Wrong password") : "";
    }

    /** Tries what is typed. */
    async function submit(event) {
      event.preventDefault();
      busy.value = true;
      wrong.value = !(await tryLogin(password.value));
      now.value = Date.now();
      if (lockedUntil.value > now.value) {
        // After the wait there is nothing wrong yet.
        wrong.value = false;
      }
      busy.value = false;
    }

    return () => (
      <main class="login">
        <form class="login__form" onSubmit={submit}>
          <h1>GSDV</h1>
          <label>
            {t("Password")}
            <input
              name="password"
              type="password"
              autocomplete="current-password"
              autofocus
              value={password.value}
              onInput={(event) => (password.value = event.target.value)}
            />
          </label>
          {trouble() ? (
            <p class="login__wrong" role="alert">
              {trouble()}
            </p>
          ) : null}
          <button type="submit" disabled={busy.value || lockedUntil.value > now.value}>
            {t("Log in")}
          </button>
        </form>
      </main>
    );
  },
});
