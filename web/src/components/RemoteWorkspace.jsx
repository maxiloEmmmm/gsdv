import ConfigProvider from "ant-design-vue/es/config-provider";
import enUS from "ant-design-vue/es/locale/en_US";
import zhCN from "ant-design-vue/es/locale/zh_CN";
import jaJP from "ant-design-vue/es/locale/ja_JP";
import { login } from "../auth.js";
import { language } from "../i18n.js";
import LoginForm from "./LoginForm.jsx";
import RemoteShell from "./RemoteShell.jsx";

const locales = { english: enUS, chinese: zhCN, japanese: jaJP };

/**
 * Renders the remote workspace entry.
 *
 * Applies shared UI tokens and delegates visible business UI to child modules; without a login only
 * its form shows, and nothing is asked of the server.
 */
export default function RemoteWorkspace() {
  return (
    <ConfigProvider
      locale={locales[language.value]}
      theme={{
        token: {
          colorPrimary: "#2563EB",
          borderRadius: 6,
        },
      }}
    >
      {login.value === "in" ? <RemoteShell /> : login.value === "out" ? <LoginForm /> : null}
    </ConfigProvider>
  );
}
