import { createApp } from "vue";
import "ant-design-vue/dist/reset.css";
import "./styles.css";
import { startLogin } from "./auth.js";
import { language, setLanguage } from "./i18n.js";
import RemoteWorkspace from "./components/RemoteWorkspace.jsx";

// The language of gsdv comes with its data; the form before that takes the browser's.
const own = { zh: "chinese", ja: "japanese" }[navigator.language.slice(0, 2)];
setLanguage(own ?? language.value);
void startLogin();
createApp(RemoteWorkspace).mount("#app");
