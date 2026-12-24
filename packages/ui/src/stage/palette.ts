export interface Palette {
	/** [色相, 飽和度 %, 亮度 %] */
	main: [number, number, number]
	second: [number, number, number]
}

/** 鋰的焰色 */
export const LITHIUM: Palette = { main: [346, 95, 64], second: [18, 95, 66] }

export const hsla = ([h, s, l]: [number, number, number], alpha: number, lighter = 0) =>
	`hsla(${h}, ${s}%, ${Math.min(l + lighter, 97)}%, ${alpha})`

/** 從 RGBA 像素挑出最鮮明的兩個色相 */
export function pickPalette(pixels: Uint8ClampedArray): Palette {
	const buckets = Array.from({ length: 24 }, () => 0)
	let total = 0
	for (let i = 0; i < pixels.length; i += 4) {
		const [r, g, b] = [pixels[i] / 255, pixels[i + 1] / 255, pixels[i + 2] / 255]
		const max = Math.max(r, g, b)
		const chroma = max - Math.min(r, g, b)
		total++
		if (chroma < 0.12) continue
		const hue =
			max === r
				? ((g - b) / chroma + 6) % 6
				: max === g
					? (b - r) / chroma + 2
					: (r - g) / chroma + 4
		buckets[Math.floor(hue * 4) % 24] += chroma
	}
	const best = buckets.indexOf(Math.max(...buckets))
	// 黑白封面沒有可用的顏色
	if (!total || buckets[best] / total < 0.01) return LITHIUM
	const distance = (i: number) => Math.min(Math.abs(i - best), 24 - Math.abs(i - best))
	const others = buckets.map((weight, i) => (distance(i) >= 3 ? weight : 0))
	const other = others.indexOf(Math.max(...others))
	const main = best * 15 + 7
	const second = others[other] > buckets[best] * 0.12 ? other * 15 + 7 : (main + 35) % 360
	// 統一亮度，深色封面取出的字才看得清楚
	return { main: [main, 88, 66], second: [second, 85, 68] }
}

export async function coverPalette(url: string): Promise<Palette> {
	try {
		const image = new Image()
		image.crossOrigin = 'anonymous'
		image.src = url
		await image.decode()
		const canvas = document.createElement('canvas')
		canvas.width = canvas.height = 40
		const context = canvas.getContext('2d', { willReadFrequently: true })!
		context.drawImage(image, 0, 0, 40, 40)
		return pickPalette(context.getImageData(0, 0, 40, 40).data)
	} catch {
		// 伺服器不允許跨來源讀取
		return LITHIUM
	}
}
