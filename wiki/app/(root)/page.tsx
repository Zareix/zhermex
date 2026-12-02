import { basePath } from '@/lib/shared';

export default function RootRedirectPage() {
  const target = `${basePath}/en`;

  return (
    <main style={{ padding: '2rem', fontFamily: 'system-ui, sans-serif' }}>
      <p>
        Redirecting to <a href={target}>{target}</a>…
      </p>
      <script
        dangerouslySetInnerHTML={{
          __html: `window.location.replace(${JSON.stringify(target)});`,
        }}
      />
    </main>
  );
}
