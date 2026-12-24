import { untrack } from 'svelte'
import { message } from './api'
import type { Page } from './types'

/** 逐頁載入的清單。reset 之後，較早送出的請求回來也會被忽略。 */
export class Paged<T> {
	items = $state.raw<T[]>([])
	total = $state<number>()
	hasMore = $state(true)
	loading = $state(false)
	error = $state<string>()
	#load: ((offset: number) => Promise<Page<T>>) | null = null
	#generation = 0
	/** 來源端的位移；篩掉影片後可能比 items 多 */
	#pages = 0
	#pageSize: number

	constructor(pageSize: number) {
		this.#pageSize = pageSize
	}

	reset(load: (offset: number) => Promise<Page<T>>) {
		this.#load = load
		this.#generation++
		this.#pages = 0
		this.items = []
		this.total = undefined
		this.hasMore = true
		this.loading = false
		// reset 是在 $effect 裡呼叫的，不能讓它依賴清單自己的狀態
		void untrack(() => this.more())
	}

	async more() {
		if (!this.#load || this.loading || !this.hasMore) return
		const generation = this.#generation
		this.loading = true
		this.error = undefined
		try {
			const page = await this.#load(this.#pages * this.#pageSize)
			if (generation !== this.#generation) return
			this.#pages++
			this.items = [...this.items, ...page.items]
			this.total = page.total
			this.hasMore = page.hasMore
		} catch (e) {
			if (generation !== this.#generation) return
			this.error = message(e)
		} finally {
			if (generation === this.#generation) this.loading = false
		}
	}
}
