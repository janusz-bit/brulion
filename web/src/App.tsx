import { useEffect } from 'react';
import type { BrulionClient } from '@/rpc';
import { AppShell } from '@/shell/AppShell';
import { useAppStore } from '@/store/appStore';

export interface AppProps {
  client?: BrulionClient;
}

export function App({ client }: AppProps) {
  const bootstrap = useAppStore((s) => s.bootstrap);

  useEffect(() => {
    void bootstrap(client);
  }, [bootstrap, client]);

  return <AppShell />;
}

export default App;
