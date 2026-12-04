import { createApp } from "vue";
import App from "./App.vue";
import "./style.css";
import { applyTheme, getInitialTheme } from "./utils/theme";

applyTheme(getInitialTheme(), false);

createApp(App).mount("#app");
