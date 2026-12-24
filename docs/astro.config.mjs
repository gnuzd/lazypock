// @ts-check
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';

// https://astro.build/config
export default defineConfig({
	site: 'https://lazypock.gnuzd.dev',
	integrations: [
		starlight({
			title: 'Lazypock',
			customCss: ['./src/styles/theme.css'],
			sidebar: [
				{
					label: 'Start',
					items: [
						{ label: 'Get started', slug: 'getting-started' },
						{ label: 'Studio', slug: 'studio' },
						{ label: 'AI and agents', slug: 'ai' },
					],
				},
				{
					label: 'Server',
					items: [
						{ label: 'REST API', slug: 'rest-api' },
						{ label: 'Rules and access', slug: 'rules' },
						{ label: 'Sessions and passwords', slug: 'auth' },
						{ label: 'Files and images', slug: 'files' },
						{ label: 'Hooks', slug: 'hooks' },
						{ label: 'Cron jobs', slug: 'crons' },
						{ label: 'Plugins', slug: 'plugins' },
						{ label: 'Backup and restore', slug: 'backup' },
					],
				},
				{
					// Copied from lazypock-ts/docs by scripts/sync.mjs on dev/build.
					label: 'SDK',
					items: [{ autogenerate: { directory: 'sdk' } }],
				},
			],
		}),
	],
});
