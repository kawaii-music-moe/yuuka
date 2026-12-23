/**
 * プッシュ通知（Web Push）の登録と設定。サーバー側は `crates/yuuka-device/src/web_push`、通知の表示は
 * `public/sw.js`。ブラウザの購読（この端末）と、アカウントの設定（すべての端末）を扱う。
 */
import { toBase64 } from "../utils/base64";
import { request } from "./http";

const SUBSCRIPTIONS_URL = "/api/me/push-subscriptions";

export type PushState = {
	/** サーバーの公開鍵。null ならこのサーバーではプッシュ通知を使えない。 */
	publicKey: string | null;
	/** アカウントの設定。Discord を連携している人は、設定するまでオフ。 */
	enabled: boolean;
	hideContent: boolean;
	discordLinked: boolean;
	/** 登録済みの端末の宛先。 */
	endpoints: string[];
};

/** この端末でプッシュ通知を使えるか。`install` はホーム画面に追加すれば使える（iPhone・iPad）。 */
export type PushSupport = "ok" | "install" | "unsupported";

export function detectPushSupport(env: {
	hasPush: boolean;
	userAgent: string;
	maxTouchPoints: number;
	standalone: boolean;
}): PushSupport {
	if (env.hasPush) return "ok";
	// iPadOS の Safari は Mac を名乗るので、タッチの有無で見分ける。
	const ios =
		/iPhone|iPad|iPod/.test(env.userAgent) ||
		(/Macintosh/.test(env.userAgent) && env.maxTouchPoints > 1);
	return ios && !env.standalone ? "install" : "unsupported";
}

export function pushSupport(): PushSupport {
	return detectPushSupport({
		hasPush:
			"serviceWorker" in navigator &&
			"PushManager" in window &&
			"Notification" in window,
		userAgent: navigator.userAgent,
		maxTouchPoints: navigator.maxTouchPoints,
		standalone: window.matchMedia("(display-mode: standalone)").matches,
	});
}

export const getPushState = () => request<PushState>(SUBSCRIPTIONS_URL);

export async function savePushSettings(
	patch: Partial<Pick<PushState, "enabled" | "hideContent">>,
): Promise<void> {
	await request("/api/me/push-settings", {
		method: "PUT",
		body: JSON.stringify(patch),
	});
}

/** ブラウザの鍵（ArrayBuffer）を、サーバーの公開鍵と同じ base64url にする。 */
export function toBase64Url(buffer: ArrayBuffer): string {
	return toBase64(new Uint8Array(buffer))
		.replaceAll("+", "-")
		.replaceAll("/", "_")
		.replace(/=+$/, "");
}

async function currentSubscription(): Promise<PushSubscription | null> {
	if (!("serviceWorker" in navigator)) return null;
	const registration = await navigator.serviceWorker.getRegistration();
	return (await registration?.pushManager?.getSubscription()) ?? null;
}

/** この端末が、いまの利用者の端末として登録されているか。 */
export async function isThisDeviceRegistered(
	state: PushState,
): Promise<boolean> {
	const subscription = await currentSubscription();
	return (
		subscription !== null && state.endpoints.includes(subscription.endpoint)
	);
}

/** 通知が許可されなかった。 */
export class PushPermissionError extends Error {}

/** この端末で受け取る。通知の許可を求めるので、必ずボタンを押したときに呼ぶ。 */
export async function enableOnThisDevice(publicKey: string): Promise<void> {
	if ((await Notification.requestPermission()) !== "granted")
		throw new PushPermissionError("notification permission was not granted");
	const { pushManager } = await navigator.serviceWorker.ready;
	let subscription = await pushManager.getSubscription();
	const key = subscription?.options.applicationServerKey;
	if (subscription && (!key || toBase64Url(key) !== publicKey)) {
		// 別の鍵で作った購読には、このサーバーから送れない。
		await subscription.unsubscribe();
		subscription = null;
	}
	subscription ??= await pushManager.subscribe({
		userVisibleOnly: true,
		applicationServerKey: publicKey,
	});
	await request(SUBSCRIPTIONS_URL, {
		method: "POST",
		body: JSON.stringify(subscription),
	});
}

/**
 * この端末で受け取るのをやめる。サーバーに伝わらなくても、ブラウザの購読を消せば届かなくなる
 * （サーバー側の登録は、次に送ったときに失効とわかって消える）。
 */
export async function disableOnThisDevice(): Promise<void> {
	const subscription = await currentSubscription();
	if (!subscription) return;
	try {
		await request(SUBSCRIPTIONS_URL, {
			method: "DELETE",
			body: JSON.stringify({ endpoint: subscription.endpoint }),
		});
	} catch {
		/* 上のとおり、伝わらなくてもよい */
	}
	await subscription.unsubscribe();
}

/** すべての端末の登録を外す（なくした端末に届かないようにするとき）。 */
export async function removeAllDevices(): Promise<void> {
	await request(SUBSCRIPTIONS_URL, {
		method: "DELETE",
		body: JSON.stringify({ all: true }),
	});
	await (await currentSubscription())?.unsubscribe();
}

/** ブラウザに残っている購読が、いまの利用者のものでなければ消す。 */
export async function releaseUnregisteredSubscription(): Promise<void> {
	const subscription = await currentSubscription();
	if (!subscription) return;
	const { endpoints } = await getPushState();
	if (!endpoints.includes(subscription.endpoint))
		await subscription.unsubscribe();
}
