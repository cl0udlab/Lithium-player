/** 雜湊路由：`#/album/來源/識別碼?q=...` */
function read() {
	const [path, search = ''] = location.hash.replace(/^#\/?/, '').split('?')
	return {
		parts: path.split('/').filter(Boolean).map(decodeURIComponent),
		query: new URLSearchParams(search)
	}
}

export const route = $state(read())

window.addEventListener('hashchange', () => Object.assign(route, read()))

export function link(...parts: string[]): string {
	return `#/${parts.map(encodeURIComponent).join('/')}`
}
