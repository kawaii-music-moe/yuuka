import { createApp } from "vue";
import App from "./App.vue";
import router from "./router";
import "./styles/base.css";
import { applyWhenLoaded } from "./utils/deferredStylesheet";

document
	.querySelectorAll<HTMLLinkElement>('link[rel="stylesheet"][media="print"]')
	.forEach(applyWhenLoaded);
createApp(App).use(router).mount("#app");
if ("serviceWorker" in navigator) {
	window.addEventListener("load", () =>
		navigator.serviceWorker.register("/sw.js"),
	);
	// 開いたままの PWA で通知をタップしたとき、sw.js が移動先を知らせてくる。
	navigator.serviceWorker.addEventListener("message", (event) => {
		if (
			event.data?.type === "open-notification" &&
			typeof event.data.url === "string"
		)
			router.push(event.data.url);
	});
}
