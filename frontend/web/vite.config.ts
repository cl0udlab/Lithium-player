import { sveltekit } from '@sveltejs/kit/vite'
import tailwindcss from '@tailwindcss/vite'
import { defineConfig, type Plugin } from 'vite'

// 從 'lucide-svelte' 匯入會讓建置載入全部三千多個圖示，在 Raspberry Pi 上記憶體會不夠。
// 改寫成只載入用到的檔案；名稱對不上時建置會直接報錯。
function lucideIcons(): Plugin {
	return {
		name: 'lucide-icons',
		apply: 'build',
		enforce: 'pre',
		transform(code, id) {
			if (id.includes('/node_modules/') || !/\.(svelte|ts)$/.test(id)) return
			const result = code.replace(
				/import\s*\{([^}]*)\}\s*from\s*['"]lucide-svelte['"]/g,
				(_, names: string) =>
					names
						.split(',')
						.map((name) => name.trim())
						.filter(Boolean)
						.map((name) => {
							const [icon, alias = icon] = name.split(/\s+as\s+/)
							const file = icon.replace(/(?<!^)([A-Z]|\d+)/g, '-$1').toLowerCase()
							return `import ${alias} from 'lucide-svelte/icons/${file}'`
						})
						.join(';')
			)
			if (result !== code) return { code: result, map: null }
		}
	}
}

export default defineConfig({
	plugins: [lucideIcons(), tailwindcss(), sveltekit()]
})
