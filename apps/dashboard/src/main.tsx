import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import './index.css';
import { LinkProvider } from '@astryxdesign/core/Link';
import { Theme } from '@astryxdesign/core/theme';
import { team581Theme } from '@team581/astryx-theme/themes/team581';
import { QueryClientProvider } from '@tanstack/react-query';
import { Link, RouterProvider, createRouter } from '@tanstack/react-router';
import { queryClient } from './queries';
import { routeTree } from './routeTree.gen';

const router = createRouter({ routeTree });
declare module '@tanstack/react-router' {
	interface Register {
		router: typeof router;
	}
}
createRoot(document.querySelector('#root')!).render(
	<StrictMode>
		<Theme theme={team581Theme} mode="system">
			<LinkProvider component={Link}>
				<QueryClientProvider client={queryClient}>
					<RouterProvider router={router} />
				</QueryClientProvider>
			</LinkProvider>
		</Theme>
	</StrictMode>,
);
