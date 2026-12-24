import type { Track } from './types.ts'

export interface LyricsQuery {
	title: string
	artist: string
	album: string
	duration: number
}

const TIMED = /\[\d{1,3}:\d{1,2}/

/**
 * 來源自己的歌詞優先。沒有歌詞或沒有時間軸時才上網找。
 * 線上服務失敗而且來源也沒有歌詞時會丟出錯誤，和「沒有歌詞」區分開來。
 */
export async function loadLyrics(
	track: Track,
	own: Promise<string | null>,
	online: ((query: LyricsQuery) => Promise<string | null>) | null
): Promise<string | null> {
	const mine = (await own.catch(() => null))?.trim() || null
	if ((mine && TIMED.test(mine)) || !online) return mine
	const { title, album, duration } = track
	const artist = track.artist === '未知演出者' ? '' : track.artist
	try {
		const found = await online({ title, artist, album, duration })
		return found && (!mine || TIMED.test(found)) ? found : mine
	} catch (error) {
		if (mine) return mine
		throw error
	}
}
