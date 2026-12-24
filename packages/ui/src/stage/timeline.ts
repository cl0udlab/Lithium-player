import type { LyricLine } from '../utils/lyrics'

/** 演出時最小的活動單位，通常是一個字 */
export interface Unit {
	text: string
	start: number
	end: number
	/** 0–1 的固定亂數，讓同一個字每次演出都一樣 */
	seed: number
	/** 這個單位之前可以換行 */
	breakable: boolean
	space: boolean
}

export interface StageLine {
	units: Unit[]
	translation: string
	rtl: boolean
	/** 開始出現與開始退場的時間 */
	show: number
	hide: number
	/** 退場花的秒數，下一句緊接著時比較短 */
	exit: number
	start: number
	end: number
}

/** 句子唱完後間奏還很長時，過這麼久就退場 */
const LINGER = 4
const LEAD = 0.7
const EXIT = 0.75

const segmenter = new Intl.Segmenter(undefined, { granularity: 'grapheme' })
const RTL = /[\u0590-\u08ff\ufb1d-\ufdff\ufe70-\ufeff]/
/** 字母會相連或重新排列的文字，拆開會壞掉，以整個詞為單位 */
const JOINED = /[\u0590-\u0dff\u0f00-\u109f\u1780-\u17ff\ufb1d-\ufdff\ufe70-\ufeff]/
const CJK = /[\u2e80-\u9fff\uac00-\ud7af\uf900-\ufaff\uff00-\uffef]/
/** 不能放在行首的標點 */
const TRAILING = /^[\p{Pe}\p{Pf}、。，．・！？!?,.:;：；…ー～]/u

export function random(seed: number): number {
	const x = Math.sin(seed * 127.1 + 311.7) * 43758.5453
	return x - Math.floor(x)
}

function split(text: string): string[] {
	if (JOINED.test(text)) return text.split(/(\s+)/).filter(Boolean)
	return Array.from(segmenter.segment(text), (s) => s.segment)
}

function toUnits(line: LyricLine, singing: number, index: number): Unit[] {
	const words = line.words ?? [{ time: line.time, end: line.time + singing, text: line.text }]
	const units: Unit[] = []
	for (const word of words) {
		const parts = split(word.text)
		const voiced = parts.filter((p) => p.trim()).length || 1
		const step = (word.end - word.time) / voiced
		let sung = 0
		for (const text of parts) {
			const previous = units[units.length - 1]
			const space = !text.trim()
			const start = word.time + step * sung
			units.push({
				text,
				start,
				end: space ? start : start + step,
				seed: random(index * 97 + units.length),
				breakable:
					!!previous &&
					(previous.space || ((CJK.test(text) || CJK.test(previous.text)) && !TRAILING.test(text))),
				space
			})
			if (!space) sung++
		}
	}
	while (units.at(-1)?.space) units.pop()
	while (units[0]?.space) units.shift()
	return units
}

export function buildTimeline(lines: LyricLine[], total: number): StageLine[] {
	const stage: StageLine[] = []
	lines.forEach((line, i) => {
		if (!line.text) return
		const next = lines[i + 1]?.time ?? Math.max(total, line.time + 5)
		const gap = Math.max(next - line.time, 0.2)
		// 只有逐句時間時依字數估計，不要把長間奏也算成在唱
		const length = split(line.text).length
		const units = toUnits(line, Math.min(gap * 0.85, Math.max(1.2, length * 0.3)), i)
		if (!units.length) return
		const previous = stage.at(-1)
		const start = Math.min(line.time, units[0].start)
		const end = units.at(-1)!.end
		// 提早出場，但盡量等上一句唱完；連著唱的句子至少留一點換場時間
		const lead = previous
			? Math.min(LEAD, Math.max(start - previous.end, 0.3), (start - previous.start) * 0.4)
			: LEAD
		const show = start - lead
		if (previous && previous.hide > show - 0.1) {
			previous.hide = show - 0.1
			previous.exit = Math.min(EXIT, lead * 0.5 + 0.1)
		}
		stage.push({
			units,
			translation: line.translations.join('　'),
			rtl: RTL.test(line.text),
			show,
			hide: Math.max(end, line.time) + LINGER,
			exit: EXIT,
			start,
			end
		})
	})
	return stage
}
