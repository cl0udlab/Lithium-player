import { convertFileSrc, invoke } from '@tauri-apps/api/core'
import type { CoverRef } from './types'

export { invoke }

export function coverUrl(cover: CoverRef | null | undefined, size: number): string | null {
	if (!cover) return null
	return 'url' in cover ? cover.url : convertFileSrc(`${cover.source}/${cover.id}/${size}`, 'cover')
}

export const fileUrl = (path: string) => convertFileSrc(path)

export function message(error: unknown): string {
	return error instanceof Error ? error.message : String(error)
}
