// ブラウザでのファイル読み込み・画像縮小（送信前の前処理）。

/** Blob を base64（data URL の本体部分）にする。 */
export function readAsBase64(blob: Blob): Promise<string> {
	return new Promise((resolve, reject) => {
		const reader = new FileReader();
		reader.onload = () =>
			resolve(
				typeof reader.result === "string"
					? (reader.result.split(",")[1] ?? "")
					: "",
			);
		reader.onerror = () =>
			reject(new Error("ファイルを読み込めませんでした。"));
		reader.readAsDataURL(blob);
	});
}

/**
 * 画像を長辺 `maxEdge` px 以下の JPEG に縮小する。HEIC など、ブラウザが描画できない形式は `null`
 * （呼び出し側で元のファイルをそのまま使う）。
 */
export async function downscaleImage(
	file: Blob,
	maxEdge: number,
	quality = 0.85,
): Promise<Blob | null> {
	let bitmap: ImageBitmap;
	try {
		bitmap = await createImageBitmap(file);
	} catch {
		return null;
	}
	const scale = Math.min(1, maxEdge / Math.max(bitmap.width, bitmap.height));
	const canvas = document.createElement("canvas");
	canvas.width = Math.round(bitmap.width * scale);
	canvas.height = Math.round(bitmap.height * scale);
	canvas.getContext("2d")?.drawImage(bitmap, 0, 0, canvas.width, canvas.height);
	bitmap.close();
	return new Promise((resolve) =>
		canvas.toBlob((blob) => resolve(blob), "image/jpeg", quality),
	);
}

/** 送信前に写真を縮小するときの長辺（px）。スマホの写真でもリクエスト上限（10MB）に収まり、文字も読める解像度。 */
export const UPLOAD_IMAGE_MAX_EDGE = 2000;

/**
 * ファイルを送信用の base64 と MIME にする。`downscale` なら長辺 {@link UPLOAD_IMAGE_MAX_EDGE} px の JPEG に
 * 縮小する（描画できない形式は元のファイルのまま）。`resized` は縮小して JPEG にしたか。
 */
export async function encodeForUpload(
	file: File,
	downscale: boolean,
): Promise<{ base64: string; mimeType: string; resized: boolean }> {
	const resized = downscale
		? await downscaleImage(file, UPLOAD_IMAGE_MAX_EDGE)
		: null;
	if (resized)
		return {
			base64: await readAsBase64(resized),
			mimeType: "image/jpeg",
			resized: true,
		};
	return {
		base64: await readAsBase64(file),
		mimeType: file.type,
		resized: false,
	};
}
