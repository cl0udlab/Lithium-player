import { toast } from '@lithium/ui'
import { listen } from '@tauri-apps/api/event'
import { invoke, message } from '../api'
import { loadLyrics } from '../lyrics'
import { nextIndex, ordered, shuffled, without, type Queue, type QueueItem } from '../queue'
import type { PlayerEvent, PlayerStatus, SignalPath, Track } from '../types'
import { prefs } from './prefs.svelte'
import { sources } from './sources.svelte'

/** 連續這麼多首都放不出來就停下，避免伺服器掛掉時把整個佇列跳光 */
const MAX_FAILURES = 3
/** 播放超過一半或四分鐘才算聽過 (Last.fm 的慣例) */
const SCROBBLE_SECONDS = 240

class Player {
	queue = $state.raw<Queue>({ items: [], index: -1 })
	status = $state<PlayerStatus>('stopped')
	position = $state(0)
	duration = $state(0)
	signal = $state.raw<SignalPath | null>(null)
	/** undefined 代表還在載入 */
	lyrics = $state<string | null>()
	/** 線上歌詞服務連不上 */
	lyricsFailed = $state(false)

	current = $derived<Track | null>(this.queue.items[this.queue.index]?.track ?? null)
	currentUid = $derived(this.queue.items[this.queue.index]?.uid ?? null)
	isPlaying = $derived(this.status === 'playing' || this.status === 'loading')

	#uid = 0
	#serial = 0
	/** 引擎認得的播放代號 → 佇列項目。單曲循環時同一項目會有多個代號。 */
	#tokens = new Map<string, QueueItem>()
	#token: string | null = null
	#next: { token: string; uid: number } | null = null
	#positionAt = 0
	#failures = 0
	#listened = 0
	#scrobbled = false
	#lyricsRequest = 0

	async init() {
		await listen<PlayerEvent>('player', ({ payload }) => this.#handle(payload))
		this.setVolume(prefs.volume)
	}

	/** 引擎每 250ms 回報一次位置，中間用時間推算，歌詞才會順 */
	now(): number {
		if (this.status !== 'playing') return this.position
		const position = this.position + (performance.now() - this.#positionAt) / 1000
		return this.duration ? Math.min(position, this.duration) : position
	}

	playList(tracks: Track[], index = 0) {
		const items = tracks.map((track) => ({ uid: this.#uid++, track }))
		this.queue = { items, index }
		if (prefs.shuffle) this.queue = shuffled(this.queue)
		this.#failures = 0
		this.#start()
	}

	shuffleList(tracks: Track[]) {
		prefs.shuffle = true
		this.playList(tracks, Math.floor(Math.random() * tracks.length))
	}

	playAt(index: number) {
		this.queue = { ...this.queue, index }
		this.#failures = 0
		this.#start()
	}

	add(tracks: Track[], position: 'next' | 'end') {
		if (!this.current) return this.playList(tracks)
		const added = tracks.map((track) => ({ uid: this.#uid++, track }))
		const { items, index } = this.queue
		const at = position === 'next' ? index + 1 : items.length
		this.queue = { items: items.toSpliced(at, 0, ...added), index }
		this.syncNext()
		toast.success(
			position === 'next' ? '接著播放' : '已加入佇列',
			tracks.length > 1 ? `${tracks.length} 首歌` : tracks[0].title
		)
	}

	remove(uid: number) {
		this.queue = without(this.queue, uid)
		this.syncNext()
	}

	clear() {
		this.queue = { items: [], index: -1 }
		this.#token = this.#next = null
		this.#tokens.clear()
		this.status = 'stopped'
		this.#call('stop')
	}

	toggle() {
		if (!this.current) return
		if (this.status === 'stopped') this.#start()
		else this.#call(this.isPlaying ? 'pause' : 'resume')
	}

	next() {
		const { items, index } = this.queue
		if (index + 1 < items.length) this.playAt(index + 1)
		else if (prefs.repeat !== 'off' && items.length) this.playAt(0)
	}

	previous() {
		if (this.now() > 3 || this.queue.index <= 0) this.seek(0)
		else this.playAt(this.queue.index - 1)
	}

	seek(seconds: number) {
		if (this.status === 'stopped') {
			if (this.current) this.#start(seconds)
			return
		}
		this.#setPosition(seconds)
		this.#call('seek', { seconds })
	}

	setVolume(volume: number) {
		prefs.volume = volume
		// 聽覺對音量是對數的，平方曲線讓滑桿的感受較均勻
		this.#call('set_volume', { volume: volume * volume })
	}

	toggleShuffle() {
		prefs.shuffle = !prefs.shuffle
		this.queue = prefs.shuffle ? shuffled(this.queue) : ordered(this.queue)
		this.syncNext()
	}

	cycleRepeat() {
		prefs.repeat = ({ off: 'all', all: 'one', one: 'off' } as const)[prefs.repeat]
		this.syncNext()
	}

	/** 告訴引擎下一首是什麼。沒有變動就不重送，否則已預先解碼的內容會被丟掉。 */
	syncNext(force = false) {
		if (!this.#token) return
		const item = this.queue.items[nextIndex(this.queue, prefs.repeat)]
		if (!force && item?.uid === this.#next?.uid) return
		this.#next = item ? { token: this.#issue(item), uid: item.uid } : null
		this.#call('set_next', { track: item ? this.#ref(this.#next!.token, item.track) : null })
	}

	#issue(item: QueueItem): string {
		const token = `${item.uid}-${this.#serial++}`
		this.#tokens.set(token, item)
		return token
	}

	#ref(token: string, { source, id, duration, replayGain }: Track) {
		return { token, source, id, duration: duration || null, replayGain: replayGain ?? null }
	}

	#start(start = 0) {
		const item = this.queue.items[this.queue.index]
		if (!item) return
		this.#tokens.clear()
		this.#next = null
		this.#token = this.#issue(item)
		this.status = 'loading'
		this.#began(item.track, start)
		const token = this.#token
		invoke('play', { track: this.#ref(token, item.track), start }).catch((e) =>
			this.#failed(token, message(e))
		)
		this.syncNext()
	}

	/** 開始播放一首歌時的共通處理 */
	#began(track: Track, position = 0) {
		this.#setPosition(position)
		this.duration = track.duration
		this.#listened = 0
		this.#scrobbled = false
		this.reloadLyrics()
		sources
			.get(track.source)
			?.scrobble?.(track, false)
			.catch(() => {})
	}

	async reloadLyrics() {
		const track = this.current
		if (!track) return
		const request = ++this.#lyricsRequest
		this.lyrics = undefined
		this.lyricsFailed = false
		let lyrics: string | null = null
		let failed = false
		try {
			lyrics = await loadLyrics(
				track,
				sources.get(track.source)?.lyrics(track) ?? Promise.resolve(null),
				prefs.onlineLyrics ? (song) => invoke('find_lyrics', { song }) : null
			)
		} catch {
			failed = true
		}
		if (request !== this.#lyricsRequest) return
		this.lyrics = lyrics
		this.lyricsFailed = failed
	}

	#setPosition(position: number) {
		this.position = position
		this.#positionAt = performance.now()
	}

	#handle(event: PlayerEvent) {
		switch (event.type) {
			case 'state':
				if (event.token !== this.#token) return
				if (event.status === 'playing') {
					this.#failures = 0
					this.#count(event.position - this.position)
				}
				this.status = event.status
				this.#setPosition(event.position)
				if (event.duration) this.duration = event.duration
				break
			case 'advanced': {
				const item = this.#tokens.get(event.token)
				const index = item ? this.queue.items.indexOf(item) : -1
				if (!item || index < 0) return
				this.#token = event.token
				this.#next = null
				this.queue = { ...this.queue, index }
				this.#began(item.track)
				this.syncNext()
				break
			}
			case 'ended':
				if (event.token !== this.#token) return
				this.#stopped()
				break
			case 'signal':
				this.signal = event.path
				break
			case 'notice':
				toast.info(event.message)
				break
			case 'error':
				if (event.device) {
					toast.error('音訊裝置無法使用', event.message)
					this.#stopped()
				} else if (event.token) {
					this.#failed(event.token, event.message)
				}
		}
	}

	#stopped() {
		this.#token = this.#next = null
		this.status = 'stopped'
		this.#setPosition(0)
	}

	#failed(token: string, reason: string) {
		if (token !== this.#token) return
		toast.error(`無法播放「${this.current?.title}」`, reason)
		this.#stopped()
		const { items, index } = this.queue
		if (++this.#failures < MAX_FAILURES && index + 1 < items.length) {
			this.queue = { items, index: index + 1 }
			this.#start()
		}
	}

	/** 只累計實際聽到的時間，跳轉不算 */
	#count(delta: number) {
		const track = this.current
		if (!track || delta <= 0 || delta > 1.5) return
		this.#listened += delta
		const needed = Math.min(this.duration / 2, SCROBBLE_SECONDS)
		if (this.#scrobbled || !needed || this.#listened < needed) return
		this.#scrobbled = true
		sources
			.get(track.source)
			?.scrobble?.(track, true)
			.catch(() => {})
	}

	#call(command: string, args?: Record<string, unknown>) {
		invoke(command, args).catch((e) => toast.error('播放器發生錯誤', message(e)))
	}
}

export const player = new Player()
