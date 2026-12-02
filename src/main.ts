import { createApp } from "vue";
import { createPinia } from "pinia";
import App from "./App.vue";
import "./style.css";
import { initKeyboardLayout } from "./keyboardLayout";

initKeyboardLayout();
createApp(App).use(createPinia()).mount("#app");
