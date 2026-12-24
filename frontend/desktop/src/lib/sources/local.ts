import { formatQuality } from '../format.ts'
import { ALBUM_PAGE, TRACK_PAGE } from '../types.ts'
import type { Album, MusicSource, Track } from '../types.ts'

export const LOCAL = 'local'

export interface LocalTrack {
	id: number
	title: string
	artist: string
	album: string
	albumKey: string
	trackNumber: number | null
	discNumber: number | null
	duration: number
	sampleRate: number | null
	bitDepth: number | null
	bitrate: number | null
	codec: string
}

interface LocalAlbum {
	key: string
	title: string
	artist: string
	year: number | null
	tracks: number
	coverTrack: number
}

type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>

function toTrack(t: LocalTrack): Track {
	return {
		key: `${LOCAL}:${t.id}`,
		source: LOCAL,
		id: String(t.id),
		title: t.title,
		artist: t.artist,
		album: t.album,
		albumId: t.albumKey,
		duration: t.duration,
		cover: { source: LOCAL, id: String(t.id) },
		trackNumber: t.trackNumber,
		discNumber: t.discNumber,
		quality: formatQuality({ ...t, bits: t.bitDepth })
	}
}

function toAlbum(a: LocalAlbum): Album {
	return {
		source: LOCAL,
		id: a.key,
		title: a.title,
		artist: a.artist,
		year: a.year ? String(a.year) : undefined,
		cover: { source: LOCAL, id: String(a.coverTrack) },
		trackCount: a.tracks
	}
}

export function createLocalSource(invoke: Invoke): MusicSource {
	const albums = async (query: string, newest: boolean, limit: number, offset: number) => {
		const page = await invoke<{ items: LocalAlbum[]; total: number }>('library_albums', {
			query,
			newest,
			limit,
			offset
		})
		return { items: page.items.map(toAlbum), total: page.total }
	}
	const tracks = async (query: string, limit: number, offset: number) => {
		const page = await invoke<{ items: LocalTrack[]; total: number }>('library_tracks', {
			query,
			limit,
			offset
		})
		return { items: page.items.map(toTrack), total: page.total }
	}
	const paged = <T>(page: { items: T[]; total: number }, offset: number) => ({
		...page,
		hasMore: offset + page.items.length < page.total
	})

	return {
		id: LOCAL,
		name: '本機音樂',
		kind: 'local',
		albums: async (query, offset) => paged(await albums(query, false, ALBUM_PAGE, offset), offset),
		recentAlbums: async () => (await albums('', true, 20, 0)).items,
		tracks: async (query, offset) => paged(await tracks(query, TRACK_PAGE, offset), offset),
		album: async (id) => {
			const items = (await invoke<LocalTrack[]>('library_album', { key: id })).map(toTrack)
			if (!items.length) throw new Error('找不到這張專輯')
			const artists = new Set(items.map((t) => t.artist))
			return {
				source: LOCAL,
				id,
				title: items[0].album,
				artist: artists.size > 1 ? '多位演出者' : items[0].artist,
				cover: items[0].cover,
				trackCount: items.length,
				tracks: items
			}
		},
		search: async (query) => {
			const [a, t] = await Promise.all([albums(query, false, 12, 0), tracks(query, 30, 0)])
			return { albums: a.items, tracks: t.items }
		},
		lyrics: (track) => invoke('library_lyrics', { id: Number(track.id) })
	}
}
