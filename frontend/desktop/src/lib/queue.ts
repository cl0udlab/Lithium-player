import type { Track } from './types.ts'

export type Repeat = 'off' | 'all' | 'one'

export interface QueueItem {
	/** 遞增編號，同一首歌加入兩次也分得開，關閉隨機時用來還原順序 */
	uid: number
	track: Track
}

export interface Queue {
	items: QueueItem[]
	index: number
}

/** 自然播完後該播哪一首，-1 代表停止 */
export function nextIndex(queue: Queue, repeat: Repeat): number {
	if (!queue.items.length || queue.index < 0) return -1
	if (repeat === 'one') return queue.index
	if (queue.index + 1 < queue.items.length) return queue.index + 1
	return repeat === 'all' ? 0 : -1
}

export function shuffled(queue: Queue, random = Math.random): Queue {
	const current = queue.items[queue.index]
	const rest = queue.items.filter((item) => item !== current)
	for (let i = rest.length - 1; i > 0; i--) {
		const j = Math.floor(random() * (i + 1))
		;[rest[i], rest[j]] = [rest[j], rest[i]]
	}
	return current ? { items: [current, ...rest], index: 0 } : { items: rest, index: queue.index }
}

export function ordered(queue: Queue): Queue {
	const current = queue.items[queue.index]
	const items = [...queue.items].sort((a, b) => a.uid - b.uid)
	return { items, index: current ? items.indexOf(current) : queue.index }
}

/** 不能移除正在播放的那首 */
export function without(queue: Queue, uid: number): Queue {
	const at = queue.items.findIndex((item) => item.uid === uid)
	if (at < 0 || at === queue.index) return queue
	return {
		items: queue.items.toSpliced(at, 1),
		index: at < queue.index ? queue.index - 1 : queue.index
	}
}
