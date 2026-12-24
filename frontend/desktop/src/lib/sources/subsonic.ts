import { formatQuality } from '../format.ts'
import { ALBUM_PAGE, TRACK_PAGE } from '../types.ts'
import type { Album, CoverRef, MusicSource, SourceConfig, Track } from '../types.ts'

export type Request = <T>(target: string, params?: Record<string, string | number>) => Promise<T>

interface Song {
	id: string
	title?: string
	artist?: string
	album?: string
	albumId?: string
	duration?: number
	coverArt?: string
	track?: number
	discNumber?: number
	suffix?: string
	bitDepth?: number
	samplingRate?: number
	bitRate?: number
	isVideo?: boolean
	replayGain?: Track['replayGain']
}

interface SubsonicAlbum {
	id: string
	name?: string
	artist?: string
	year?: number
	coverArt?: string
	songCount?: number
	song?: Song[]
}

interface StructuredLyrics {
	synced?: boolean
	offset?: number
	line?: { start?: number; value?: string }[]
}

function timestamp(ms: number): string {
	const seconds = Math.max(0, ms) / 1000
	const minutes = Math.floor(seconds / 60)
	return `[${String(minutes).padStart(2, '0')}:${(seconds % 60).toFixed(2).padStart(5, '0')}]`
}

/** OpenSubsonic 的結構化歌詞轉成 LRC，優先使用有時間軸的版本 */
export function toLrc(entries: StructuredLyrics[]): string | null {
	const usable = entries.filter((e) => e.line?.some((l) => l.value?.trim()))
	const entry = usable.find((e) => e.synced) ?? usable[0]
	if (!entry) return null
	// 規格：offset 為正代表歌詞要提早出現
	const offset = entry.offset ?? 0
	return entry
		.line!.map((l) =>
			entry.synced && l.start !== undefined
				? timestamp(l.start - offset) + (l.value ?? '')
				: (l.value ?? '')
		)
		.join('\n')
}

export function createSubsonicSource(config: SourceConfig, request: Request): MusicSource {
	const source = config.id
	const cover = (id?: string): CoverRef | null => (id ? { source, id } : null)

	const toTrack = (s: Song): Track => ({
		key: `${source}:${s.id}`,
		source,
		id: String(s.id),
		title: s.title || String(s.id),
		artist: s.artist ?? '未知演出者',
		album: s.album ?? '',
		albumId: s.albumId ? String(s.albumId) : null,
		duration: s.duration ?? 0,
		cover: cover(s.coverArt),
		trackNumber: s.track,
		discNumber: s.discNumber,
		quality: formatQuality({
			codec: s.suffix,
			bits: s.bitDepth,
			sampleRate: s.samplingRate,
			bitrate: s.bitRate
		}),
		replayGain: s.replayGain,
		origin: { server: config.identity ?? '', id: String(s.id) }
	})
	const toAlbum = (a: SubsonicAlbum): Album => ({
		source,
		id: String(a.id),
		title: a.name ?? '',
		artist: a.artist ?? '',
		year: a.year ? String(a.year) : undefined,
		cover: cover(a.coverArt),
		trackCount: a.songCount
	})
	const songs = (list?: Song[]) => (list ?? []).filter((s) => !s.isVideo).map(toTrack)

	const search3 = async (query: string, params: Record<string, number>) => {
		const reply = await request<{ searchResult3?: { album?: SubsonicAlbum[]; song?: Song[] } }>(
			'search3',
			{ query, artistCount: 0, albumCount: 0, songCount: 0, ...params }
		)
		return reply.searchResult3 ?? {}
	}
	const albumList = async (type: string, size: number, offset: number) => {
		const reply = await request<{ albumList2?: { album?: SubsonicAlbum[] } }>('getAlbumList2', {
			type,
			size,
			offset
		})
		return reply.albumList2?.album ?? []
	}

	return {
		id: source,
		name: config.name,
		kind: 'subsonic',
		albums: async (query, offset) => {
			const list = query
				? ((await search3(query, { albumCount: ALBUM_PAGE, albumOffset: offset })).album ?? [])
				: await albumList('alphabeticalByName', ALBUM_PAGE, offset)
			return { items: list.map(toAlbum), hasMore: list.length === ALBUM_PAGE }
		},
		recentAlbums: async () => (await albumList('newest', 20, 0)).map(toAlbum),
		album: async (id) => {
			const { album } = await request<{ album: SubsonicAlbum }>('getAlbum', { id })
			return { ...toAlbum(album), tracks: songs(album.song) }
		},
		tracks: async (query, offset) => {
			// OpenSubsonic 規定空字串會回傳所有歌曲
			const { song = [] } = await search3(query, { songCount: TRACK_PAGE, songOffset: offset })
			return { items: songs(song), hasMore: song.length === TRACK_PAGE }
		},
		playlists: async () => {
			const reply = await request<{
				playlists?: { playlist?: (SubsonicAlbum & { id: string })[] }
			}>('getPlaylists')
			return (reply.playlists?.playlist ?? []).map((p) => ({
				source,
				id: String(p.id),
				name: p.name ?? '',
				cover: cover(p.coverArt),
				trackCount: p.songCount
			}))
		},
		playlist: async (id) => {
			const { playlist } = await request<{
				playlist: { name?: string; coverArt?: string; entry?: Song[] }
			}>('getPlaylist', { id })
			const tracks = songs(playlist.entry)
			return {
				source,
				id,
				name: playlist.name ?? '',
				cover: cover(playlist.coverArt),
				trackCount: tracks.length,
				tracks
			}
		},
		search: async (query) => {
			const { album = [], song } = await search3(query, { albumCount: 12, songCount: 30 })
			return { albums: album.map(toAlbum), tracks: songs(song) }
		},
		lyrics: async (track) => {
			try {
				const reply = await request<{ lyricsList?: { structuredLyrics?: StructuredLyrics[] } }>(
					'getLyricsBySongId',
					{ id: track.id }
				)
				const lrc = toLrc(reply.lyricsList?.structuredLyrics ?? [])
				if (lrc) return lrc
			} catch {
				// 舊版 Subsonic 沒有這個方法，改用 getLyrics
			}
			const reply = await request<{ lyrics?: { value?: string } }>('getLyrics', {
				artist: track.artist,
				title: track.title
			})
			return reply.lyrics?.value || null
		},
		scrobble: async (track, submission) => {
			await request('scrobble', { id: track.id, submission: String(submission) })
		}
	}
}
