import type { SourceConfig, Track } from './types.ts'

/**
 * 同一台 Subsonic 可能同時被直連、也接在 Lithium 後端上。合併多個來源的結果時，
 * 同一首歌只留直連的版本：音質設定才有效，也不會讓後端再下載一份。
 *
 * 識別碼相同就是同一首。網址寫法不同（例如內網 IP 與網域）會讓識別碼對不上，
 * 這時改用歌曲 ID 加歌名判斷。
 */
export function dedupeTracks(
	tracks: Track[],
	sources: Pick<SourceConfig, 'id' | 'kind'>[]
): Track[] {
	const direct = new Set(sources.filter((s) => s.kind === 'subsonic').map((s) => s.id))
	const byServer = new Set<string>()
	const byTitle = new Set<string>()
	for (const { source, origin, title } of tracks) {
		if (!origin || !direct.has(source)) continue
		byServer.add(`${origin.server}/${origin.id}`)
		byTitle.add(`${origin.id}\n${title}`)
	}
	return tracks.filter(
		({ source, origin, title }) =>
			!origin ||
			direct.has(source) ||
			!(byServer.has(`${origin.server}/${origin.id}`) || byTitle.has(`${origin.id}\n${title}`))
	)
}
