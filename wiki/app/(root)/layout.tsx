import type { ReactNode } from 'react';

import { basePath } from '@/lib/shared';

export default function RootLayout({ children }: { children: ReactNode }) {
  return (
    <html lang="en">
      <head>
        <meta httpEquiv="refresh" content={`0;url=${basePath}/en`} />
      </head>
      <body>{children}</body>
    </html>
  );
}
