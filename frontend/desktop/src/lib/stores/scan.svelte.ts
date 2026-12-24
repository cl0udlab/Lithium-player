import { toast } from '@lithium/ui'
import { listen } from '@tauri-apps/api/event'
import { invoke, message } from '../api'

interface ScanReport {
	added: number
	updated: number
	removed: number
	failed: string[]
	unavailable: string[]
}

class Scan {
	folders = $state.raw<string[]>([])
	running = $state(false)
	progress = $state({ done: 0, total: 0 })
	report = $state.raw<ScanReport | null>(null)
	/** 每次掃描完加一，讓畫面知道要重新載入 */
	version = $state(0)

	async init() {
		await listen<{ done: number; total: number }>('scan', (e) => (this.progress = e.payload))
		await this.load()
	}
	async load() {
		this.folders = await invoke<string[]>('library_folders')
	}
	async add(path: string) {
		await invoke('library_add_folder', { path })
		await this.load()
		await this.start()
	}
	async remove(path: string) {
		await invoke('library_remove_folder', { path })
		await this.load()
		this.version++
	}
	async start() {
		if (this.running) return
		this.running = true
		this.progress = { done: 0, total: 0 }
		try {
			this.report = await invoke<ScanReport>('library_scan')
			this.version++
		} catch (e) {
			toast.error('掃描失敗', message(e))
		} finally {
			this.running = false
		}
	}
}

export const scan = new Scan()
