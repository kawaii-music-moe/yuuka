/**
 * このブラウザの PWA で登録したプッシュ通知（Web Push）を消す。管理画面からログアウトした端末に、通知が
 * 届き続けないようにするため。サーバー側の登録は、次に送ったときに失効とわかって消える。
 */
export async function releasePushSubscription(): Promise<void> {
	if (!("serviceWorker" in navigator)) return;
	const registration = await navigator.serviceWorker.getRegistration("/");
	const subscription = await registration?.pushManager?.getSubscription();
	await subscription?.unsubscribe();
}
