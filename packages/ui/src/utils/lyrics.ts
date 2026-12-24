export interface LyricWord {
	time: number
	end: number
	text: string
}

export interface LyricLine {
	time: number
	text: string
	translations: string[]
	/** 逐字時間，只有 enhanced LRC 才有 */
	words?: LyricWord[]
}

const TIME_TAG = /\[(\d{1,3}):(\d{1,2}(?:[.:]\d{1,3})?)\]/g
const WORD_TAG = /<(\d{1,3}):(\d{1,2}(?:[.:]\d{1,3})?)>/g

const toSeconds = (minutes: string, seconds: string) =>
	parseInt(minutes) * 60 + parseFloat(seconds.replace(':', '.'))

/** `<00:01.00>字<00:01.50>` 的最後一個標記是整句的結束時間 */
function parseWords(text: string): LyricWord[] | undefined {
	const tags = [...text.matchAll(WORD_TAG)]
	const words = tags
		.map((tag, i) => {
			const next = tags[i + 1]
			const time = toSeconds(tag[1], tag[2])
			return {
				time,
				end: next ? Math.max(time, toSeconds(next[1], next[2])) : time + 0.4,
				text: text.slice(tag.index + tag[0].length, next?.index)
			}
		})
		.filter((word) => word.text)
	return words.length ? words : undefined
}

export function parseLyrics(lyricsText: string): LyricLine[] {
	const entries: { time: number; text: string; order: number; words?: LyricWord[] }[] = []
	lyricsText.split('\n').forEach((line, order) => {
		const tags = [...line.matchAll(TIME_TAG)]
		if (tags.length === 0) return
		const raw = line.replace(TIME_TAG, '').trim()
		const text = raw.replace(WORD_TAG, '').trim()
		// 重複段落共用一行時，逐字時間只對得上第一次
		const words = tags.length === 1 ? parseWords(raw) : undefined
		for (const tag of tags) {
			entries.push({ time: toSeconds(tag[1], tag[2]), text, order, words })
		}
	})
	entries.sort((a, b) => a.time - b.time || a.order - b.order)

	const lines: LyricLine[] = []
	for (const { time, text, words } of entries) {
		const last = lines[lines.length - 1]
		if (last && Math.abs(last.time - time) < 0.01) {
			if (text) last.translations.push(text)
			continue
		}
		lines.push({ time, text, translations: [], ...(words && { words }) })
	}
	return lines
}

/** 沒有時間軸的歌詞仍然可以閱讀，只去掉 [ar:...] 之類的標頭 */
export function plainLyrics(lyricsText: string): string {
	return lyricsText.replace(/^\s*\[[a-z#]+:.*\]\s*$/gim, '').trim()
}

export function currentLyricIndex(lines: LyricLine[], currentTime: number): number {
	let index = -1
	for (let i = 0; i < lines.length; i++) {
		if (lines[i].time > currentTime) break
		index = i
	}
	return index
}
