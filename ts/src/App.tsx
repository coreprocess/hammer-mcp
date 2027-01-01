import { FluentProvider } from '@fluentui/react-components';
import { MutationCache, QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createBrowserRouter } from 'react-router';
import { RouterProvider } from 'react-router/dom';
import { AlertsPage } from './alerts/AlertsPage.tsx';
import { isFinalError } from './api.ts';
import { BansPage } from './bans/BansPage.tsx';
import { LanguageProvider } from './language/LanguageContext.tsx';
import { NotFoundPage } from './shell/NotFoundPage.tsx';
import { RouteError } from './shell/RouteError.tsx';
import { Shell } from './shell/Shell.tsx';
import { ShutdownPage } from './shutdown/ShutdownPage.tsx';
import { SignInGate } from './signin/SignInGate.tsx';
import { useTheme } from './theme.ts';
import { Notifications } from './ui/notify.tsx';

const ATTEMPTS = 2;

const queryClient: QueryClient = new QueryClient({
    defaultOptions: {
        queries: { retry: (failures, error) => failures < ATTEMPTS - 1 && !isFinalError(error) },
    },
    // whoever changed something sees the result when the change is reported as done
    mutationCache: new MutationCache({ onSuccess: () => queryClient.invalidateQueries() }),
});

const router = createBrowserRouter([
    {
        element: <Shell />,
        errorElement: <RouteError />,
        children: [
            { index: true, element: <BansPage /> },
            { path: 'shutdown', element: <ShutdownPage /> },
            { path: 'alerts', element: <AlertsPage /> },
            { path: '*', element: <NotFoundPage /> },
        ],
    },
]);

export function App() {
    return (
        <FluentProvider theme={useTheme()}>
            <QueryClientProvider client={queryClient}>
                <LanguageProvider>
                    <Notifications>
                        <SignInGate>
                            <RouterProvider router={router} />
                        </SignInGate>
                    </Notifications>
                </LanguageProvider>
            </QueryClientProvider>
        </FluentProvider>
    );
}
