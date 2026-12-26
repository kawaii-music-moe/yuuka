// Google アカウントの連携の開始。「連携サービス」（IntegratedOverlay）と「メールの要約」（MailSettings）で共有する。
import { settingsApi } from "$lib/api/services";
import { toastError } from "$lib/stores/toast";

/**
 * Google の認可画面へページごと移る。gmail は Gmail の読み取りも求めるとき。
 * 許可を終えると「連携サービス › 外部アカウント連携」に結果付きで戻ってくる。
 */
export async function startGoogleOAuth(
	opts: { gmail?: boolean } = {},
): Promise<void> {
	try {
		const res = await settingsApi.googleOAuthUrl(opts);
		if (res.url) window.location.href = res.url;
	} catch (e) {
		toastError(e);
	}
}
