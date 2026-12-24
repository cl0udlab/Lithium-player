import { ALBUM_PAGE, TRACK_PAGE } from '../types.ts'
import type { Album, CoverRef, MusicSource, SourceConfig, Track } from '../types.ts'
import type { Request } from './subsonic.ts'

interface LithiumTrack {
	id: number
	title: string
	artist?: string | null
	album?: string | null
	cover_art?: string | null
	duration?: number | null
	kind?: 'music' | 'stream'
	url?: string | null
	album_id?: number | null
	track_number?: number | null
	disc_number?: number | null
}

interface LithiumAlbum {
	id: number
	title: string
	album_artist: string
	cover_art?: string | null
	release_date?: string | null
	total_tracks?: number | null
	tracks?: LithiumTrack[]
}

/** 後端以 `subsonic://<伺服器識別碼>/<歌曲 ID>` 記錄 Subsonic 曲目 */
export function parseOrigin(url?: string | null): Track['origin'] {
	const match = url?.match(/^subsonic:\/\/([^/]+)\/(.+)$/)
	return match ? { server: match[1], id: decodeURIComponent(match[2]) } : undefined
}

export function createLithiumSource(config: SourceConfig, request: Request): MusicSource {
	const source = config.id
	const cover = (id?: string | null): CoverRef | null => {
		if (!id) return null
		return /^https?:\/\//.test(id) ? { url: id } : { source, id }
	}
	const toTrack = (t: LithiumTrack): Track => {
		// music 與 stream 是兩張表，ID 會重複
		const id = `${t.kind === 'stream' ? 'stream' : 'music'}-${t.id}`
		return {
			key: `${source}:${id}`,
			source,
			id,
			title: t.title,
			artist: t.artist ?? '未知演出者',
			album: t.album ?? '',
			albumId: t.album_id ? String(t.album_id) : null,
			duration: t.duration ?? 0,
			cover: cover(t.cover_art),
			trackNumber: t.track_number,
			discNumber: t.disc_number,
			origin: parseOrigin(t.url)
		}
	}
	const toAlbum = (a: LithiumAlbum): Album => ({
		source,
		id: String(a.id),
		title: a.title,
		artist: a.album_artist,
		year: a.release_date?.slice(0, 4),
		cover: cover(a.cover_art),
		trackCount: a.total_tracks ?? undefined
	})
	const list = async <T>(path: string, q: string, size: number, offset: number) => {
		const page = Math.floor(offset / size) + 1
		const reply = await request<{ items: T[]; total: number }>(path, { page, size, q })
		return { ...reply, hasMore: page * size < reply.total }
	}
	const albums = async (q: string, size: number, offset: number) => {
		const page = await list<LithiumAlbum>('/library/albums', q, size, offset)
		return { ...page, items: page.items.map(toAlbum) }
	}
	const tracks = async (q: string, size: number, offset: number) => {
		const page = await list<LithiumTrack>('/library/tracks', q, size, offset)
		return { ...page, items: page.items.map(toTrack) }
	}

	return {
		id: source,
		name: config.name,
		kind: 'lithium',
		albums: (query, offset) => albums(query, ALBUM_PAGE, offset),
		// 後端沒有「最近加入」的排序，用第一頁代替
		recentAlbums: async () => (await albums('', 20, 0)).items,
		tracks: (query, offset) => tracks(query, TRACK_PAGE, offset),
		album: async (id) => {
			const album = await request<LithiumAlbum>(`/library/albums/${id}`)
			return { ...toAlbum(album), tracks: (album.tracks ?? []).map(toTrack) }
		},
		playlists: async () => {
			const playlists = await request<{ id: number; name: string }[]>('/playlist/playlist')
			return playlists.map((p) => ({ source, id: String(p.id), name: p.name, cover: null }))
		},
		playlist: async (id) => {
			const playlist = await request<{
				name: string
				tracks: { track?: LithiumTrack | null; streamtrack?: LithiumTrack | null }[]
			}>(`/playlist/playlist/${id}`)
			const items = playlist.tracks.flatMap(({ track, streamtrack }) => {
				if (track) return toTrack({ ...track, kind: 'music' })
				return streamtrack ? toTrack({ ...streamtrack, kind: 'stream' }) : []
			})
			return {
				source,
				id,
				name: playlist.name,
				cover: items.find((t) => t.cover)?.cover ?? null,
				trackCount: items.length,
				tracks: items
			}
		},
		search: async (query) => {
			const [a, t] = await Promise.all([albums(query, 12, 0), tracks(query, 30, 0)])
			return { albums: a.items, tracks: t.items }
		},
		lyrics: async (track) => {
			const [kind, id] = track.id.split('-')
			return (await request<{ lyrics: string | null }>(`/stream/${kind}/${id}/lyrics`)).lyrics
		}
	}
}
