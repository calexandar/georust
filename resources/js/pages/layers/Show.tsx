import { Link, router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import AppLayout from '../../components/AppLayout';
import {
    buttonDanger,
    buttonPrimary,
    buttonSecondary,
    Card,
    EmptyState,
    FieldError,
    inputClass,
    labelClass,
    PageHeader,
    SectionTitle,
} from '../../components/ui';
import { formatDate } from '../../format';
import type { Dataset, Datastore, Layer, LayerVersion, Organization, Style } from '../../types';

export default function Show({
    organization,
    layer,
    dataset,
    datastore,
    versions,
    styles,
    associated_style_ids,
    can_manage,
}: {
    organization: Organization;
    layer: Layer;
    dataset: Dataset;
    datastore: Datastore;
    versions: LayerVersion[];
    styles: Style[];
    associated_style_ids: number[];
    can_manage: boolean;
}) {
    const layerUrl = `/organizations/${organization.id}/layers/${layer.public_id}`;

    function destroy() {
        if (confirm(`Delete the layer “${layer.title}”? Its configuration history will be removed.`)) {
            router.delete(layerUrl);
        }
    }

    return (
        <AppLayout title={layer.title}>
            <PageHeader
                title={layer.title}
                description={`${layer.name} · ${datastore.name}`}
                actions={
                    <>
                        <Link href={`/organizations/${organization.id}/layers`} className={buttonSecondary}>
                            All layers
                        </Link>
                        <Link href={`${layerUrl}/preview`} className={buttonSecondary}>
                            Preview
                        </Link>
                        {can_manage && (
                            <button type="button" onClick={destroy} className={buttonDanger}>
                                Delete
                            </button>
                        )}
                    </>
                }
            />

            <div className="grid gap-6 lg:grid-cols-3">
                <div className="space-y-6 lg:col-span-2">
                    <Card>
                        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Layer metadata</SectionTitle>
                            <div className="flex items-center gap-2">
                                <StatusBadge layer={layer} />
                                {layer.published_at && (
                                    <span className="text-xs text-zinc-500 dark:text-zinc-400">
                                        Published {formatDate(layer.published_at)}
                                    </span>
                                )}
                            </div>
                        </div>
                        <dl className="grid gap-4 p-5 sm:grid-cols-2">
                            <Detail label="Source dataset">{dataset.name}</Detail>
                            <Detail label="Kind">{dataset.kind === 'raster' ? 'Raster' : 'Vector'}</Detail>
                            <Detail label="Native CRS">{layer.native_srid ? `EPSG:${layer.native_srid}` : '—'}</Detail>
                            <Detail label="Output CRS">
                                {layer.output_srids.length > 0
                                    ? layer.output_srids.map((srid) => `EPSG:${srid}`).join(', ')
                                    : '—'}
                            </Detail>
                            {dataset.kind === 'raster' && dataset.raster ? (
                                <>
                                    <Detail label="Raster size">
                                        {dataset.raster.width.toLocaleString()} ×{' '}
                                        {dataset.raster.height.toLocaleString()}
                                    </Detail>
                                    <Detail label="Bands">
                                        {dataset.raster.bands
                                            .map((band) => `band-${band.index} (${band.data_type})`)
                                            .join(', ') || '—'}
                                    </Detail>
                                    <Detail label="Driver">
                                        {dataset.raster.driver || '—'}
                                        {dataset.raster.cloud_optimized ? ' (COG)' : ''}
                                    </Detail>
                                    <Detail label="Geotransform">
                                        {dataset.raster.geo_transform
                                            ? dataset.raster.geo_transform.map((value) => value.toFixed(4)).join(', ')
                                            : '—'}
                                    </Detail>
                                </>
                            ) : (
                                <>
                                    <Detail label="Geometry">{dataset.geometry_type ?? '—'}</Detail>
                                    <Detail label="Features">
                                        {dataset.feature_count !== null ? dataset.feature_count.toLocaleString() : '—'}
                                    </Detail>
                                    <Detail label="Attributes">
                                        {layer.exposed_attributes.length} of {dataset.attributes.length} exposed
                                    </Detail>
                                    <Detail label="Default / maximum limit">
                                        {layer.default_limit.toLocaleString()} / {layer.max_limit.toLocaleString()}
                                    </Detail>
                                </>
                            )}
                            <Detail label="Default style">{layer.default_style ?? '—'}</Detail>
                            <Detail label="Bounds">
                                {layer.bounds ? layer.bounds.map((value) => value.toFixed(4)).join(', ') : '—'}
                            </Detail>
                            <Detail label="Public identifier">{layer.public_id}</Detail>
                        </dl>

                        {layer.abstract_text && (
                            <div className="border-t border-zinc-200 px-5 py-4 dark:border-zinc-800">
                                <p className="text-xs font-medium text-zinc-500 uppercase dark:text-zinc-400">
                                    Abstract
                                </p>
                                <p className="mt-1 text-sm text-zinc-700 dark:text-zinc-300">{layer.abstract_text}</p>
                            </div>
                        )}

                        {layer.keywords.length > 0 && (
                            <div className="flex flex-wrap gap-2 border-t border-zinc-200 px-5 py-4 dark:border-zinc-800">
                                {layer.keywords.map((keyword) => (
                                    <span
                                        key={keyword}
                                        className="rounded-full bg-zinc-100 px-2 py-0.5 text-xs font-medium text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300"
                                    >
                                        {keyword}
                                    </span>
                                ))}
                            </div>
                        )}

                        {layer.attribution && (
                            <div className="border-t border-zinc-200 px-5 py-4 text-sm text-zinc-500 dark:border-zinc-800 dark:text-zinc-400">
                                {layer.attribution}
                            </div>
                        )}
                    </Card>

                    {can_manage && (
                        <Card>
                            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                                <SectionTitle>Configuration</SectionTitle>
                            </div>
                            <LayerForm
                                key={`${layer.default_style ?? ''}:${layer.updated_at}`}
                                organizationId={organization.id}
                                layer={layer}
                                dataset={dataset}
                            />
                        </Card>
                    )}

                    <Card>
                        <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>{dataset.kind === 'raster' ? 'Bands' : 'Schema'}</SectionTitle>
                        </div>
                        {dataset.kind === 'raster' ? (
                            dataset.raster && dataset.raster.bands.length > 0 ? (
                                <table className="w-full text-left text-sm">
                                    <thead className="bg-zinc-50 text-xs text-zinc-500 uppercase dark:bg-zinc-950 dark:text-zinc-400">
                                        <tr>
                                            <th className="px-5 py-2 font-medium">Band</th>
                                            <th className="px-5 py-2 font-medium">Type</th>
                                            <th className="px-5 py-2 font-medium">NoData</th>
                                        </tr>
                                    </thead>
                                    <tbody className="divide-y divide-zinc-200 dark:divide-zinc-800">
                                        {dataset.raster.bands.map((band) => (
                                            <tr key={band.index}>
                                                <td className="px-5 py-2 font-medium">band-{band.index}</td>
                                                <td className="px-5 py-2 text-zinc-500 dark:text-zinc-400">
                                                    {band.data_type}
                                                </td>
                                                <td className="px-5 py-2 text-zinc-500 dark:text-zinc-400">
                                                    {band.nodata ?? '—'}
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            ) : (
                                <div className="p-5">
                                    <EmptyState>This dataset reports no raster bands.</EmptyState>
                                </div>
                            )
                        ) : dataset.attributes.length === 0 ? (
                            <div className="p-5">
                                <EmptyState>This dataset reports no attributes.</EmptyState>
                            </div>
                        ) : (
                            <table className="w-full text-left text-sm">
                                <thead className="bg-zinc-50 text-xs text-zinc-500 uppercase dark:bg-zinc-950 dark:text-zinc-400">
                                    <tr>
                                        <th className="px-5 py-2 font-medium">Column</th>
                                        <th className="px-5 py-2 font-medium">Type</th>
                                        <th className="px-5 py-2 font-medium">Nullable</th>
                                        <th className="px-5 py-2 font-medium">Exposed</th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-zinc-200 dark:divide-zinc-800">
                                    {dataset.attributes.map((attribute) => (
                                        <tr key={attribute.name}>
                                            <td className="px-5 py-2 font-medium">{attribute.name}</td>
                                            <td className="px-5 py-2 text-zinc-500 dark:text-zinc-400">
                                                {attribute.field_type}
                                            </td>
                                            <td className="px-5 py-2 text-zinc-500 dark:text-zinc-400">
                                                {attribute.nullable === null ? '—' : attribute.nullable ? 'Yes' : 'No'}
                                            </td>
                                            <td className="px-5 py-2">
                                                {layer.exposed_attributes.includes(attribute.name) ? 'Yes' : 'No'}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        )}
                    </Card>
                </div>

                <div className="space-y-6">
                    <LayerStylesCard
                        organizationId={organization.id}
                        layer={layer}
                        styles={styles}
                        associatedStyleIds={associated_style_ids}
                        canManage={can_manage}
                        isRaster={dataset.kind === 'raster'}
                    />

                    <PublicationCard organizationId={organization.id} layer={layer} canManage={can_manage} />

                    <Card>
                        <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Configuration history</SectionTitle>
                        </div>
                        <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                            {versions.map((version) => (
                                <li key={version.id} className="px-5 py-4">
                                    <div className="flex items-center justify-between gap-3">
                                        <span className="text-sm font-medium">Version {version.version}</span>
                                        <span className="text-xs text-zinc-500 dark:text-zinc-400">
                                            {formatDate(version.created_at)}
                                        </span>
                                    </div>
                                    <details className="mt-2">
                                        <summary className="cursor-pointer text-xs text-zinc-500 dark:text-zinc-400">
                                            Snapshot
                                        </summary>
                                        <pre className="mt-2 max-h-56 overflow-auto rounded-lg bg-zinc-50 p-3 text-xs text-zinc-600 dark:bg-zinc-950 dark:text-zinc-400">
                                            {JSON.stringify(version.configuration, null, 2)}
                                        </pre>
                                    </details>
                                </li>
                            ))}
                        </ul>
                    </Card>
                </div>
            </div>
        </AppLayout>
    );
}

function LayerStylesCard({
    organizationId,
    layer,
    styles,
    associatedStyleIds,
    canManage,
    isRaster,
}: {
    organizationId: number;
    layer: Layer;
    styles: Style[];
    associatedStyleIds: number[];
    canManage: boolean;
    isRaster: boolean;
}) {
    const layerUrl = `/organizations/${organizationId}/layers/${layer.public_id}`;
    const form = useForm({
        style_ids: associatedStyleIds,
        default_style: layer.default_style ?? '',
    });

    if (isRaster) {
        function submitColorMap(event: FormEvent<HTMLFormElement>) {
            event.preventDefault();

            form.transform(() => ({
                style_ids: [],
                default_style: form.data.default_style.trim() === '' ? null : form.data.default_style.trim(),
            }));

            form.patch(`${layerUrl}/styles`, { preserveScroll: true });
        }

        return (
            <Card>
                <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                    <SectionTitle>Styles</SectionTitle>
                </div>

                {!canManage ? (
                    <div className="space-y-2 p-5 text-sm">
                        <div className="flex items-center justify-between">
                            <span className="text-zinc-500 dark:text-zinc-400">Default color map</span>
                            <span>{layer.default_style ?? 'grayscale'}</span>
                        </div>
                        <p className="text-zinc-500 dark:text-zinc-400">
                            Raster layers render with built-in color maps.
                        </p>
                    </div>
                ) : (
                    <form onSubmit={submitColorMap} className="space-y-4 p-5">
                        <div>
                            <label htmlFor="layer-style-default" className={labelClass}>
                                Default color map
                            </label>
                            <select
                                id="layer-style-default"
                                className={`mt-1.5 ${inputClass}`}
                                value={form.data.default_style}
                                onChange={(event) => form.setData('default_style', event.target.value)}
                            >
                                <option value="">Grayscale (default)</option>
                                <option value="grayscale">Grayscale</option>
                                <option value="viridis">Viridis</option>
                                <option value="terrain">Terrain</option>
                            </select>
                            <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                                WMS and PNG WCS requests can also choose grayscale, viridis, or terrain directly.
                            </p>
                            <FieldError message={form.errors.default_style} />
                        </div>

                        <button type="submit" disabled={form.processing} className={buttonPrimary}>
                            {form.processing ? 'Saving…' : 'Save styles'}
                        </button>
                    </form>
                )}
            </Card>
        );
    }

    const associatedStyles = styles.filter((style) => form.data.style_ids.includes(style.id));
    const defaultNotAssociated =
        form.data.default_style !== '' && !associatedStyles.some((style) => style.name === form.data.default_style);

    function toggleStyle(styleId: number, checked: boolean) {
        const style = styles.find((candidate) => candidate.id === styleId);

        form.setData((data) => ({
            ...data,
            style_ids: checked ? [...data.style_ids, styleId] : data.style_ids.filter((id) => id !== styleId),
            default_style: !checked && style && data.default_style === style.name ? '' : data.default_style,
        }));
    }

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        form.transform((data) => ({
            style_ids: data.style_ids,
            default_style: data.default_style.trim() === '' ? null : data.default_style.trim(),
        }));

        form.patch(`${layerUrl}/styles`, { preserveScroll: true });
    }

    return (
        <Card>
            <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                <SectionTitle>Styles</SectionTitle>
                <Link
                    href={`/organizations/${organizationId}/styles`}
                    className="text-sm font-medium text-indigo-600 hover:text-indigo-500 dark:text-indigo-400"
                >
                    Manage
                </Link>
            </div>

            {!canManage ? (
                <div className="space-y-2 p-5 text-sm">
                    <div className="flex items-center justify-between">
                        <span className="text-zinc-500 dark:text-zinc-400">Default</span>
                        <span>{layer.default_style ?? 'Built-in style'}</span>
                    </div>
                    <p className="text-zinc-500 dark:text-zinc-400">
                        {associatedStyles.length === 0
                            ? 'No registered styles are associated.'
                            : `Associated: ${associatedStyles.map((style) => style.name).join(', ')}`}
                    </p>
                </div>
            ) : styles.length === 0 ? (
                <div className="p-5">
                    <EmptyState>
                        No styles exist in this organization yet. Create one from the{' '}
                        <Link
                            href={`/organizations/${organizationId}/styles`}
                            className="font-medium text-indigo-600 hover:text-indigo-500 dark:text-indigo-400"
                        >
                            style registry
                        </Link>
                        .
                    </EmptyState>
                </div>
            ) : (
                <form onSubmit={submit} className="space-y-4 p-5">
                    <div>
                        <span className={labelClass}>Associated styles</span>
                        <div className="mt-1.5 space-y-2">
                            {styles.map((style) => (
                                <label
                                    key={style.id}
                                    className="flex items-center gap-2 text-sm text-zinc-700 dark:text-zinc-200"
                                >
                                    <input
                                        type="checkbox"
                                        checked={form.data.style_ids.includes(style.id)}
                                        onChange={(event) => toggleStyle(style.id, event.target.checked)}
                                    />
                                    <span>{style.title}</span>
                                    <span className="text-xs text-zinc-500 dark:text-zinc-400">{style.name}</span>
                                </label>
                            ))}
                        </div>
                        <FieldError message={form.errors.style_ids} />
                    </div>

                    <div>
                        <label htmlFor="layer-style-default" className={labelClass}>
                            Default style
                        </label>
                        <select
                            id="layer-style-default"
                            className={`mt-1.5 ${inputClass}`}
                            value={form.data.default_style}
                            onChange={(event) => form.setData('default_style', event.target.value)}
                        >
                            <option value="">Built-in style</option>
                            {defaultNotAssociated && (
                                <option value={form.data.default_style}>
                                    {form.data.default_style} (not associated)
                                </option>
                            )}
                            {associatedStyles.map((style) => (
                                <option key={style.id} value={style.name}>
                                    {style.title} ({style.name})
                                </option>
                            ))}
                        </select>
                        <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                            WMS requests can choose any associated style by name; the built-in style is used when no
                            default is configured.
                        </p>
                        <FieldError message={form.errors.default_style} />
                    </div>

                    <button type="submit" disabled={form.processing} className={buttonPrimary}>
                        {form.processing ? 'Saving…' : 'Save styles'}
                    </button>
                </form>
            )}
        </Card>
    );
}

function PublicationCard({
    organizationId,
    layer,
    canManage,
}: {
    organizationId: number;
    layer: Layer;
    canManage: boolean;
}) {
    const layerUrl = `/organizations/${organizationId}/layers/${layer.public_id}`;

    function publish() {
        router.post(`${layerUrl}/publications`, {}, { preserveScroll: true });
    }

    function unpublish() {
        router.delete(`${layerUrl}/publications`, { preserveScroll: true });
    }

    function toggleEnabled() {
        router.patch(`${layerUrl}/availability`, { enabled: !layer.enabled }, { preserveScroll: true });
    }

    return (
        <Card>
            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                <SectionTitle>Publication</SectionTitle>
            </div>
            <div className="space-y-4 p-5">
                <div className="flex items-center justify-between">
                    <span className="text-sm text-zinc-500 dark:text-zinc-400">Status</span>
                    <StatusBadge layer={layer} />
                </div>

                {canManage ? (
                    <div className="space-y-2">
                        {layer.published_at ? (
                            <button type="button" onClick={unpublish} className={buttonSecondary}>
                                Unpublish
                            </button>
                        ) : (
                            <button type="button" onClick={publish} className={buttonPrimary}>
                                Publish
                            </button>
                        )}
                        <button type="button" onClick={toggleEnabled} className={buttonSecondary}>
                            {layer.enabled ? 'Disable' : 'Enable'}
                        </button>
                        <p className="text-xs text-zinc-500 dark:text-zinc-400">
                            Disabled or unpublished layers are hidden from public services.
                        </p>
                    </div>
                ) : (
                    <p className="text-sm text-zinc-500 dark:text-zinc-400">
                        Only organization administrators can change publication settings.
                    </p>
                )}
            </div>
        </Card>
    );
}

function LayerForm({ organizationId, layer, dataset }: { organizationId: number; layer: Layer; dataset: Dataset }) {
    const form = useForm({
        name: layer.name,
        title: layer.title,
        abstract_text: layer.abstract_text ?? '',
        keywords: layer.keywords.join(', '),
        attribution: layer.attribution ?? '',
        bounds_min_x: layer.bounds ? String(layer.bounds[0]) : '',
        bounds_min_y: layer.bounds ? String(layer.bounds[1]) : '',
        bounds_max_x: layer.bounds ? String(layer.bounds[2]) : '',
        bounds_max_y: layer.bounds ? String(layer.bounds[3]) : '',
        output_srids: layer.output_srids.join(', '),
        exposed_attributes: [...layer.exposed_attributes],
        default_limit: String(layer.default_limit),
        max_limit: String(layer.max_limit),
        default_style: layer.default_style ?? '',
    });

    function toggleAttribute(name: string, checked: boolean) {
        form.setData(
            'exposed_attributes',
            checked
                ? [...form.data.exposed_attributes, name]
                : form.data.exposed_attributes.filter((attribute) => attribute !== name),
        );
    }

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        form.transform((data) => ({
            ...data,
            abstract_text: data.abstract_text.trim() === '' ? null : data.abstract_text,
            keywords: splitList(data.keywords),
            attribution: data.attribution.trim() === '' ? null : data.attribution,
            bounds_min_x: optionalNumber(data.bounds_min_x),
            bounds_min_y: optionalNumber(data.bounds_min_y),
            bounds_max_x: optionalNumber(data.bounds_max_x),
            bounds_max_y: optionalNumber(data.bounds_max_y),
            output_srids: splitList(data.output_srids)
                .map(Number)
                .filter((value) => Number.isFinite(value)),
            default_limit: Number(data.default_limit || 1000),
            max_limit: Number(data.max_limit || 10000),
            default_style: data.default_style.trim() === '' ? null : data.default_style,
        }));

        form.patch(`/organizations/${organizationId}/layers/${layer.public_id}`, { preserveScroll: true });
    }

    return (
        <form onSubmit={submit} className="space-y-4 p-5">
            <div className="grid gap-4 sm:grid-cols-2">
                <div>
                    <label htmlFor="layer-name" className={labelClass}>
                        Name
                    </label>
                    <input
                        id="layer-name"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.name}
                        onChange={(event) => form.setData('name', event.target.value)}
                    />
                    <FieldError message={form.errors.name} />
                </div>

                <div>
                    <label htmlFor="layer-title" className={labelClass}>
                        Title
                    </label>
                    <input
                        id="layer-title"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.title}
                        onChange={(event) => form.setData('title', event.target.value)}
                    />
                    <FieldError message={form.errors.title} />
                </div>
            </div>

            <div>
                <label htmlFor="layer-abstract" className={labelClass}>
                    Abstract
                </label>
                <textarea
                    id="layer-abstract"
                    rows={3}
                    className={`mt-1.5 ${inputClass}`}
                    value={form.data.abstract_text}
                    onChange={(event) => form.setData('abstract_text', event.target.value)}
                />
                <FieldError message={form.errors.abstract_text} />
            </div>

            <div className="grid gap-4 sm:grid-cols-2">
                <div>
                    <label htmlFor="layer-keywords" className={labelClass}>
                        Keywords
                    </label>
                    <input
                        id="layer-keywords"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.keywords}
                        onChange={(event) => form.setData('keywords', event.target.value)}
                    />
                    <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">Comma separated.</p>
                    <FieldError message={form.errors.keywords} />
                </div>

                <div>
                    <label htmlFor="layer-attribution" className={labelClass}>
                        Attribution
                    </label>
                    <input
                        id="layer-attribution"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.attribution}
                        onChange={(event) => form.setData('attribution', event.target.value)}
                    />
                    <FieldError message={form.errors.attribution} />
                </div>
            </div>

            <div>
                <span className={labelClass}>Bounds</span>
                <div className="mt-1.5 grid grid-cols-2 gap-2 sm:grid-cols-4">
                    <input
                        aria-label="Minimum X"
                        placeholder="min X"
                        className={inputClass}
                        value={form.data.bounds_min_x}
                        onChange={(event) => form.setData('bounds_min_x', event.target.value)}
                    />
                    <input
                        aria-label="Minimum Y"
                        placeholder="min Y"
                        className={inputClass}
                        value={form.data.bounds_min_y}
                        onChange={(event) => form.setData('bounds_min_y', event.target.value)}
                    />
                    <input
                        aria-label="Maximum X"
                        placeholder="max X"
                        className={inputClass}
                        value={form.data.bounds_max_x}
                        onChange={(event) => form.setData('bounds_max_x', event.target.value)}
                    />
                    <input
                        aria-label="Maximum Y"
                        placeholder="max Y"
                        className={inputClass}
                        value={form.data.bounds_max_y}
                        onChange={(event) => form.setData('bounds_max_y', event.target.value)}
                    />
                </div>
                <FieldError message={(form.errors as Record<string, string | undefined>).bounds} />
            </div>

            <div className={`grid gap-4 ${dataset.kind === 'raster' ? '' : 'sm:grid-cols-3'}`}>
                <div>
                    <label htmlFor="layer-output-srids" className={labelClass}>
                        Output SRIDs
                    </label>
                    <input
                        id="layer-output-srids"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.output_srids}
                        onChange={(event) => form.setData('output_srids', event.target.value)}
                    />
                    <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">Comma separated EPSG codes.</p>
                    <FieldError message={form.errors.output_srids} />
                </div>

                {dataset.kind !== 'raster' && (
                    <>
                        <div>
                            <label htmlFor="layer-default-limit" className={labelClass}>
                                Default limit
                            </label>
                            <input
                                id="layer-default-limit"
                                type="number"
                                min={1}
                                className={`mt-1.5 ${inputClass}`}
                                value={form.data.default_limit}
                                onChange={(event) => form.setData('default_limit', event.target.value)}
                            />
                            <FieldError message={form.errors.default_limit} />
                        </div>

                        <div>
                            <label htmlFor="layer-max-limit" className={labelClass}>
                                Maximum limit
                            </label>
                            <input
                                id="layer-max-limit"
                                type="number"
                                min={1}
                                className={`mt-1.5 ${inputClass}`}
                                value={form.data.max_limit}
                                onChange={(event) => form.setData('max_limit', event.target.value)}
                            />
                            <FieldError message={form.errors.max_limit} />
                        </div>
                    </>
                )}
            </div>

            {dataset.kind !== 'raster' && (
                <div>
                    <span className={labelClass}>Exposed attributes</span>
                    {dataset.attributes.length === 0 ? (
                        <p className="mt-1 text-sm text-zinc-500 dark:text-zinc-400">No attributes available.</p>
                    ) : (
                        <div className="mt-1.5 grid gap-2 sm:grid-cols-2">
                            {dataset.attributes.map((attribute) => (
                                <label
                                    key={attribute.name}
                                    className="flex items-center gap-2 rounded-lg border border-zinc-200 px-3 py-2 text-sm dark:border-zinc-800"
                                >
                                    <input
                                        type="checkbox"
                                        checked={form.data.exposed_attributes.includes(attribute.name)}
                                        onChange={(event) => toggleAttribute(attribute.name, event.target.checked)}
                                    />
                                    <span className="font-medium">{attribute.name}</span>
                                    <span className="text-xs text-zinc-500 dark:text-zinc-400">
                                        {attribute.field_type}
                                    </span>
                                </label>
                            ))}
                        </div>
                    )}
                    <FieldError message={form.errors.exposed_attributes} />
                </div>
            )}

            <button type="submit" disabled={form.processing} className={buttonPrimary}>
                {form.processing ? 'Saving…' : 'Save configuration'}
            </button>
        </form>
    );
}

function StatusBadge({ layer }: { layer: Layer }) {
    if (!layer.enabled) {
        return (
            <span className="rounded-full bg-zinc-100 px-2 py-0.5 text-xs font-medium text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300">
                Disabled
            </span>
        );
    }

    if (layer.published_at) {
        return (
            <span className="rounded-full bg-emerald-50 px-2 py-0.5 text-xs font-medium text-emerald-700 dark:bg-emerald-500/10 dark:text-emerald-300">
                Published
            </span>
        );
    }

    return (
        <span className="rounded-full bg-amber-50 px-2 py-0.5 text-xs font-medium text-amber-700 dark:bg-amber-500/10 dark:text-amber-300">
            Draft
        </span>
    );
}

function Detail({ label, children }: { label: string; children: React.ReactNode }) {
    return (
        <div>
            <dt className="text-xs font-medium text-zinc-500 uppercase dark:text-zinc-400">{label}</dt>
            <dd className="mt-1 break-words text-sm text-zinc-900 dark:text-zinc-100">{children}</dd>
        </div>
    );
}

function splitList(value: string): string[] {
    return value
        .split(',')
        .map((item) => item.trim())
        .filter((item) => item !== '');
}

function optionalNumber(value: string): number | null {
    if (value.trim() === '') {
        return null;
    }

    const number = Number(value);

    return Number.isFinite(number) ? number : null;
}
