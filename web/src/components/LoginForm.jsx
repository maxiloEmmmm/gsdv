import { defineComponent, ref } from "vue";
import { tryLogin } from "../auth.js";
import { t } from "../i18n.js";

/**
 * Asks for the user name and password of the page; a right one opens it and is kept in this browser.
 *
 * Example: "admin" and a wrong password -> the form stays and says so.
 */
export default defineComponent({
  name: "LoginForm",
  setup() {
    const user = ref("");
    const password = ref("");
    const wrong = ref(false);
    const busy = ref(false);

    /** Tries what is typed. */
    async function submit(event) {
      event.preventDefault();
      busy.value = true;
      wrong.value = !(await tryLogin(user.value.trim(), password.value));
      busy.value = false;
    }

    return () => (
      <main class="login">
        <form class="login__form" onSubmit={submit}>
          <h1>GSDV</h1>
          <label>
            {t("User name")}
            <input
              name="username"
              autocomplete="username"
              autocapitalize="off"
              autofocus
              value={user.value}
              onInput={(event) => (user.value = event.target.value)}
            />
          </label>
          <label>
            {t("Password")}
            <input
              name="password"
              type="password"
              autocomplete="current-password"
              value={password.value}
              onInput={(event) => (password.value = event.target.value)}
            />
          </label>
          {wrong.value ? (
            <p class="login__wrong" role="alert">
              {t("Wrong user name or password")}
            </p>
          ) : null}
          <button type="submit" disabled={busy.value}>
            {t("Log in")}
          </button>
        </form>
      </main>
    );
  },
});
