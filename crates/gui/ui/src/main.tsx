import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';

import './styles/fonts.css';
import './styles/tokens.css';
import './styles/base.css';
import { DaemonProvider, DaemonStore, loadConnection } from './api';
import { App } from './App';
import { browserStorage } from './storage';
import { ThemeProvider } from './theme/ThemeProvider';

const root = document.getElementById('root');
if (!root) {
  throw new Error('index.html has no #root element');
}

const store = new DaemonStore(loadConnection(browserStorage()));

createRoot(root).render(
  <StrictMode>
    <ThemeProvider>
      <DaemonProvider store={store}>
        <App />
      </DaemonProvider>
    </ThemeProvider>
  </StrictMode>,
);
