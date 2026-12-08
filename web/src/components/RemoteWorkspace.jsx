import ConfigProvider from "ant-design-vue/es/config-provider";
import enUS from "ant-design-vue/es/locale/en_US";
import zhCN from "ant-design-vue/es/locale/zh_CN";
import jaJP from "ant-design-vue/es/locale/ja_JP";
import { language } from "../i18n.js";
import RemoteShell from "./RemoteShell.jsx";

const locales = { english: enUS, chinese: zhCN, japanese: jaJP };

/**
 * Renders the remote workspace entry.
 *
 * Applies shared UI tokens and delegates visible business UI to child modules.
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
      <RemoteShell />
    </ConfigProvider>
  );
}
