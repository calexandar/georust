import { useEffect, useRef, useState } from 'react';

import { buttonPrimary, Card, inputClass, labelClass, SectionTitle } from './ui';
import type { Layer, StyleDefinition } from '../types';

export default function StylePreview({
    previewUrl,
    definition,
    layers = [],
}: {
    previewUrl: string;
    definition: StyleDefinition;
    layers?: Layer[];
}) {
    const [layer, setLayer] = useState('');
    const [imageUrl, setImageUrl] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [loading, setLoading] = useState(false);
    const imageUrlRef = useRef<string | null>(null);

    useEffect(() => {
        return () => {
            if (imageUrlRef.current) {
                URL.revokeObjectURL(imageUrlRef.current);
            }
        };
    }, []);

    async function renderPreview() {
        setLoading(true);
        setError(null);

        try {
            const response = await fetch(previewUrl, {
                method: 'POST',
                credentials: 'same-origin',
                headers: {
                    'Content-Type': 'application/json',
                    Accept: 'image/png',
                },
                body: JSON.stringify({
                    definition,
                    layer: layer === '' ? null : layer,
                }),
            });

            const contentType = response.headers.get('content-type') ?? '';
            if (!response.ok || !contentType.includes('image/png')) {
                setError('The preview could not be rendered. Check the style definition and try again.');
                return;
            }

            const blob = await response.blob();
            const nextUrl = URL.createObjectURL(blob);
            if (imageUrlRef.current) {
                URL.revokeObjectURL(imageUrlRef.current);
            }
            imageUrlRef.current = nextUrl;
            setImageUrl(nextUrl);
        } catch {
            setError('The preview could not be rendered.');
        } finally {
            setLoading(false);
        }
    }

    return (
        <Card>
            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                <SectionTitle>Map preview</SectionTitle>
            </div>
            <div className="space-y-4 p-5">
                {layers.length > 0 && (
                    <div>
                        <label htmlFor="style-preview-layer" className={labelClass}>
                            Preview layer
                        </label>
                        <select
                            id="style-preview-layer"
                            className={`mt-1.5 ${inputClass}`}
                            value={layer}
                            onChange={(event) => setLayer(event.target.value)}
                        >
                            <option value="">Sample scene</option>
                            {layers.map((candidate) => (
                                <option key={candidate.id} value={candidate.public_id}>
                                    {candidate.title}
                                </option>
                            ))}
                        </select>
                    </div>
                )}

                <button type="button" onClick={renderPreview} disabled={loading} className={buttonPrimary}>
                    {loading ? 'Rendering…' : 'Render preview'}
                </button>

                {error && <p className="text-sm text-red-600 dark:text-red-400">{error}</p>}

                {imageUrl ? (
                    <img
                        src={imageUrl}
                        alt="Style preview"
                        className="w-full rounded-lg border border-zinc-200 bg-white dark:border-zinc-800"
                    />
                ) : (
                    <p className="rounded-lg border border-dashed border-zinc-300 p-6 text-center text-sm text-zinc-500 dark:border-zinc-700 dark:text-zinc-400">
                        Render the current draft to preview it on the sample scene or a layer.
                    </p>
                )}
                <p className="text-xs text-zinc-500 dark:text-zinc-400">
                    Previewing an unsaved draft does not change the saved style.
                </p>
            </div>
        </Card>
    );
}
