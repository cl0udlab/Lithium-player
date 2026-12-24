/** 每頁筆數。Lithium 後端一頁最多 100 筆。 */
export const ALBUM_PAGE = 60
export const TRACK_PAGE = 100

export interface ReplayGain {
	trackGain?: number
	albumGain?: number
	trackPeak?: number
	albumPeak?: number
}

export interface Track {
	/** `來源:識別碼`，不同來源的 ID 相同也不會混淆 */
	key: string
	source: string
	id: string
	title: string
	artist: string
	album: string
	albumId: string | null
	duration: number
	/** 封面網址 */
	cover: CoverRef | null
	trackNumber?: number | null
	discNumber?: number | null
	/** 例如 "FLAC · 24 bit · 96 kHz" */
	quality?: string
	replayGain?: ReplayGain
	/** Subsonic 來源曲目的共通識別，用來辨認從不同路徑看到的同一首歌 */
	origin?: { server: string; id: string }
}

/** 來源內的封面識別碼，或可以直接載入的網址 */
export type CoverRef = { source: string; id: string } | { url: string }

export interface Album {
	source: string
	id: string
	title: string
	artist: string
	year?: string
	cover: CoverRef | null
	trackCount?: number
}

export interface AlbumDetail extends Album {
	tracks: Track[]
}

export interface PlaylistInfo {
	source: string
	id: string
	name: string
	cover: CoverRef | null
	trackCount?: number
}

export interface PlaylistDetail extends PlaylistInfo {
	tracks: Track[]
}

export interface Page<T> {
	items: T[]
	hasMore: boolean
	total?: number
}

export interface SearchResult {
	albums: Album[]
	tracks: Track[]
}

export interface MusicSource {
	id: string
	name: string
	kind: 'local' | 'subsonic' | 'lithium'
	albums(query: string, offset: number): Promise<Page<Album>>
	recentAlbums(): Promise<Album[]>
	album(id: string): Promise<AlbumDetail>
	tracks(query: string, offset: number): Promise<Page<Track>>
	playlists?(): Promise<PlaylistInfo[]>
	playlist?(id: string): Promise<PlaylistDetail>
	search(query: string): Promise<SearchResult>
	lyrics(track: Track): Promise<string | null>
	/** 回報播放紀錄。submission 為 false 代表「正在播放」。 */
	scrobble?(track: Track, submission: boolean): Promise<void>
}

export type SourceKind = 'subsonic' | 'lithium'
export type AuthMode = 'token' | 'password' | 'apiKey'

export interface SourceConfig {
	id: string
	kind: SourceKind
	name: string
	url: string
	username: string
	auth: AuthMode
	identity: string | null
}

export interface Background {
	id: string
	type: 'image' | 'video'
	path: string
}

export interface Equalizer {
	enabled: boolean
	preampDb: number
	bandsDb: number[]
}

export interface AudioSettings {
	deviceId: string | null
	exclusive: boolean
	exclusiveTiming: 'event' | 'polling'
	bitPerfect: boolean
	sampleRate: number | null
	bitDepth: number | null
	deviceBufferMs: number
	decodeBufferMs: number
	networkBufferKb: number
	maxBitrate: number
	transcodeFormat: string
	gapless: boolean
	replayGain: 'off' | 'track' | 'album'
	replayGainPreampDb: number
	equalizer: Equalizer
}

export interface AudioDevice {
	id: string
	name: string
	isDefault: boolean
}

export interface SignalPath {
	source: {
		codec: string
		lossless: boolean
		sampleRate: number
		channels: number
		bits: number | null
		bitrate: number | null
		duration: number | null
	}
	output: {
		device: string
		exclusive: boolean
		sampleRate: number
		channels: number
		bits: number
		float: boolean
		bufferMs: number
	}
	resampled: boolean
	replayGainDb: number
	equalizer: boolean
	bitPerfect: boolean
}

/** 媒體鍵或系統面板的操作 */
export type MediaAction =
	| { action: 'play' | 'pause' | 'toggle' | 'next' | 'previous' }
	| { action: 'seekBy' | 'seekTo'; seconds: number }

export type PlayerStatus = 'stopped' | 'loading' | 'playing' | 'paused'

export type PlayerEvent =
	| {
			type: 'state'
			token: string | null
			status: PlayerStatus
			position: number
			duration: number | null
	  }
	| { type: 'advanced'; token: string }
	| { type: 'ended'; token: string }
	| { type: 'signal'; path: SignalPath | null }
	| { type: 'error'; token: string | null; message: string; device: boolean }
	| { type: 'notice'; message: string }
