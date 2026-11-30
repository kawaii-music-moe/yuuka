/**
 * Android ネイティブクライアント（`clients/android`）の配布情報。
 *
 * APK はバックエンドが `/android/agent-desk.apk` で配信する（本番デプロイ `deploy/prod/deploy-develop.sh` が
 * 生成・`crates/yuuka-web/src/static_files.rs` の `serve_android`）。`/api/client/*` の Gateway 契約ではなく
 * 静的ファイルなので、ここで直接取得する。未ビルド（404）なら null。
 */
export const ANDROID_APK_URL = "/android/agent-desk.apk";
const ANDROID_VERSION_URL = "/android/version.json";

export type AndroidAppInfo = {
	versionName: string;
	versionCode: number;
	size: number;
};

export function isAndroidAppInfo(value: unknown): value is AndroidAppInfo {
	if (!value || typeof value !== "object") return false;
	const info = value as Record<string, unknown>;
	return (
		typeof info.versionName === "string" &&
		typeof info.versionCode === "number" &&
		typeof info.size === "number"
	);
}

export async function getAndroidAppInfo(): Promise<AndroidAppInfo | null> {
	const response = await fetch(ANDROID_VERSION_URL, { cache: "no-store" });
	if (response.status === 404) return null;
	if (!response.ok) throw new Error(`Request failed: ${response.status}`);
	const body: unknown = await response.json();
	return isAndroidAppInfo(body) ? body : null;
}

/** `1964753` → `1.9 MB`。 */
export function formatBytes(size: number): string {
	if (size < 1024 * 1024) return `${Math.max(1, Math.round(size / 1024))} KB`;
	return `${(size / (1024 * 1024)).toFixed(1)} MB`;
}
