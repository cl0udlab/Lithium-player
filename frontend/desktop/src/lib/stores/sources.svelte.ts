import { invoke } from '../api'
import { createLithiumSource } from '../sources/lithium'
import { createLocalSource } from '../sources/local'
import { createSubsonicSource, type Request } from '../sources/subsonic'
import type { AuthMode, MusicSource, SourceConfig, SourceKind } from '../types'

export interface SourceInput {
	id: string | null
	kind: SourceKind
	name: string
	url: string
	username: string
	secret: string
	auth: AuthMode
}

const local = createLocalSource(invoke)

function connect(config: SourceConfig): MusicSource {
	const request: Request = (target, params = {}) =>
		invoke('source_request', {
			id: config.id,
			target,
			params: Object.entries(params).map(([key, value]) => [key, String(value)])
		})
	return config.kind === 'subsonic'
		? createSubsonicSource(config, request)
		: createLithiumSource(config, request)
}

class Sources {
	configs = $state.raw<SourceConfig[]>([])
	all = $derived<MusicSource[]>([local, ...this.configs.map(connect)])

	get(id: string): MusicSource | undefined {
		return this.all.find((s) => s.id === id)
	}
	name(id: string): string {
		return this.get(id)?.name ?? '已移除的來源'
	}
	async load() {
		this.configs = await invoke<SourceConfig[]>('sources')
	}
	async save(input: SourceInput) {
		await invoke('save_source', { input })
		await this.load()
	}
	async remove(id: string) {
		await invoke('remove_source', { id })
		await this.load()
	}
}

export const sources = new Sources()
