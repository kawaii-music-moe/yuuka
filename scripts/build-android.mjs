import { spawnSync } from "node:child_process";
import { cp, mkdir, rm } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Android ネイティブクライアント（clients/android）の配布用 APK をビルドし、バックエンドが `/android/*` で
// 配信する場所（dist/public/pwa/android）へ置く。PWA の設定画面からダウンロードできるようになる。
// 本番では deploy/prod/deploy-develop.sh が同じことをする（署名鍵・BASE_URL・versionCode も設定する）。
// サーバーの FCM の設定がそろっていなければ作らない（下の確認）。
// 必要: JDK 17 と Android SDK（platforms;android-35 / build-tools;35.0.0）。ANDROID_HOME か
// clients/android/local.properties の sdk.dir で SDK を指す。
// `pnpm build:pwa` は dist/public/pwa を作り直すため、必ずその後に実行すること。
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const androidDir = path.join(root, "clients", "android");
const target = path.join(root, "dist", "public", "pwa", "android");
const gradlew = process.platform === "win32" ? "gradlew.bat" : "./gradlew";

// アプリは FCM で起こされて通知を受け取るので、サーバーの FCM の設定（config.yaml の FCM_*・
// docs/guide/android_fcm.md）がそろっていなければ作らない（作っても使えない）。古い APK も配信しない。
// 確かめる設定ファイルは YUUKA_CONFIG_FILE で変えられる（既定はリポジトリ直下の config.yaml）。
const fcm = spawnSync(
	path.join(root, "scripts", "check-fcm-config.sh"),
	process.env.YUUKA_CONFIG_FILE ? [process.env.YUUKA_CONFIG_FILE] : [],
	{ stdio: "inherit" },
);
if (fcm.error) throw fcm.error;
if (fcm.status !== 0) {
	await rm(target, { recursive: true, force: true });
	console.log(
		"FCM の設定が無いため Android アプリ（APK）は作りません（docs/guide/android_fcm.md）",
	);
	process.exit(0);
}

const run = spawnSync(`${gradlew} --console=plain :app:exportApk`, {
	cwd: androidDir,
	stdio: "inherit",
	shell: true,
});
if (run.error) throw run.error;
if (run.status !== 0) process.exit(run.status ?? 1);

await rm(target, { recursive: true, force: true });
await mkdir(target, { recursive: true });
await cp(path.join(androidDir, "app", "build", "dist"), target, {
	recursive: true,
});
console.log(`Android APK -> ${path.relative(root, target)}`);
