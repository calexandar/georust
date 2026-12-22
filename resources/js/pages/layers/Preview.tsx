import { Link } from '@inertiajs/react';

import AppLayout from '../../components/AppLayout';
import { buttonSecondary, Card, EmptyState, PageHeader, SectionTitle } from '../../components/ui';
import { formatDate } from '../../format';
import type { Dataset, Datastore, Layer, Organization } from '../../types';

export default function Preview({
    organization,
    layer,
    dataset,
    datastore,
}: {
    organization: Organization;
    layer: Layer;
    dataset: Dataset;
    datastore: Datastore;
}) {
    const layerUrl = `/organizations/${organization.id}/layers/${layer.public_id}`;
    const attributes = dataset.attributes.filter((attribute) => layer.exposed_attributes.includes(attribute.name));
    const isRaster = dataset.kind === 'raster';

    return (
        <AppLayout title={`${layer.title} preview`}>
            <PageHeader
                title={`${layer.title} preview`}
                description="The metadata and schema public services will expose for this layer."
                actions={
                    <>
                        <Link href={layerUrl} className={buttonSecondary}>
                            Configure
                        </Link>
                        <Link href={`/organizations/${organization.id}/layers`} className={buttonSecondary}>
                            All layers
                        </Link>
                    </>
                }
            />

            <div className="grid gap-6 lg:grid-cols-3">
                <div className="space-y-6 lg:col-span-2">
                    <Card>
                        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>{isRaster ? 'Coverage metadata' : 'Collection metadata'}</SectionTitle>
                            <span
                                className={`rounded-full px-2 py-0.5 text-xs font-medium ${
                                    layer.enabled && layer.published_at
                                        ? 'bg-emerald-50 text-emerald-700 dark:bg-emerald-500/10 dark:text-emerald-300'
                                        : 'bg-zinc-100 text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300'
                                }`}
                            >
                                {layer.enabled && layer.published_at ? 'Published' : 'Not public'}
                            </span>
                        </div>

                        <dl className="grid gap-4 p-5 sm:grid-cols-2">
                            <Detail label="Identifier">{layer.name}</Detail>
                            <Detail label="Title">{layer.title}</Detail>
                            <Detail label="Dataset">{dataset.name}</Detail>
                            <Detail label="Datastore">{datastore.name}</Detail>
                            <Detail label="Kind">{isRaster ? 'Raster' : 'Vector'}</Detail>
                            {isRaster && dataset.raster ? (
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
                                </>
                            ) : (
                                <Detail label="Geometry">{dataset.geometry_type ?? '—'}</Detail>
                            )}
                            <Detail label="Native CRS">{layer.native_srid ? `EPSG:${layer.native_srid}` : '—'}</Detail>
                            <Detail label="Output CRS">
                                {layer.output_srids.length > 0
                                    ? layer.output_srids.map((srid) => `EPSG:${srid}`).join(', ')
                                    : '—'}
                            </Detail>
                            <Detail label="Extent">
                                {layer.bounds ? layer.bounds.map((value) => value.toFixed(4)).join(', ') : '—'}
                            </Detail>
                            {!isRaster && (
                                <Detail label="Default / maximum limit">
                                    {layer.default_limit.toLocaleString()} / {layer.max_limit.toLocaleString()}
                                </Detail>
                            )}
                            <Detail label="Default style">{layer.default_style ?? '—'}</Detail>
                            {layer.published_at && <Detail label="Published">{formatDate(layer.published_at)}</Detail>}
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

                    <Card>
                        <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>{isRaster ? 'Bands' : 'Exposed schema'}</SectionTitle>
                        </div>
                        {isRaster ? (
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
                                    <EmptyState>This layer exposes no raster bands.</EmptyState>
                                </div>
                            )
                        ) : attributes.length === 0 ? (
                            <div className="p-5">
                                <EmptyState>This layer exposes no attributes.</EmptyState>
                            </div>
                        ) : (
                            <table className="w-full text-left text-sm">
                                <thead className="bg-zinc-50 text-xs text-zinc-500 uppercase dark:bg-zinc-950 dark:text-zinc-400">
                                    <tr>
                                        <th className="px-5 py-2 font-medium">Column</th>
                                        <th className="px-5 py-2 font-medium">Type</th>
                                        <th className="px-5 py-2 font-medium">Nullable</th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-zinc-200 dark:divide-zinc-800">
                                    {attributes.map((attribute) => (
                                        <tr key={attribute.name}>
                                            <td className="px-5 py-2 font-medium">{attribute.name}</td>
                                            <td className="px-5 py-2 text-zinc-500 dark:text-zinc-400">
                                                {attribute.field_type}
                                            </td>
                                            <td className="px-5 py-2 text-zinc-500 dark:text-zinc-400">
                                                {attribute.nullable === null ? '—' : attribute.nullable ? 'Yes' : 'No'}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        )}
                    </Card>
                </div>

                <div className="space-y-6">
                    <Card>
                        <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Source</SectionTitle>
                        </div>
                        <dl className="space-y-4 p-5">
                            <Detail label="Type">{dataset.source.type}</Detail>
                            {isRaster ? (
                                <>
                                    <Detail label="File">{datastore.file_name ?? dataset.name}</Detail>
                                    <Detail label="Dimensions">
                                        {dataset.raster
                                            ? `${dataset.raster.width.toLocaleString()} × ${dataset.raster.height.toLocaleString()} × ${dataset.raster.bands.length}`
                                            : '—'}
                                    </Detail>
                                </>
                            ) : (
                                <>
                                    <Detail label="Layer">
                                        {dataset.source.type === 'postgis'
                                            ? `${dataset.source.schema}.${dataset.source.table}`
                                            : (dataset.source.layer ?? datastore.file_name ?? 'File')}
                                    </Detail>
                                    <Detail label="Features">
                                        {dataset.feature_count !== null ? dataset.feature_count.toLocaleString() : '—'}
                                    </Detail>
                                </>
                            )}
                            <Detail label="Public identifier">{layer.public_id}</Detail>
                        </dl>
                    </Card>

                    <Card className="p-5 text-sm text-zinc-500 dark:text-zinc-400">
                        {isRaster ? (
                            <>
                                Published raster layers are served through WMS at <code>/wms</code> and WCS at{' '}
                                <code>/wcs</code>. WMS maps use built-in color maps and fall back to grayscale when no
                                default is configured.
                            </>
                        ) : (
                            <>
                                Published layers are served through OGC API - Features and WMS at <code>/wms</code>. WMS
                                maps use the styles associated with the layer and fall back to the built-in style when
                                no default is configured.
                            </>
                        )}
                    </Card>
                </div>
            </div>
        </AppLayout>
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
