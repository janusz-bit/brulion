import './styles/fonts.css';
import './styles/tokens.css';
import './styles/app.css';

import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { initWebRuntime } from '@/rpc';
import { App } from './App';

const rootEl = document.getElementById('root');
if (!rootEl) {
  throw new Error('Missing #root element');
}

void initWebRuntime().then((runtime) => {
  createRoot(rootEl).render(
    <StrictMode>
      <App client={runtime.client} />
    </StrictMode>,
  );
});
