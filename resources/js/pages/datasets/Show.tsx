import { Link, router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { useEffect } from 'react';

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
import type { Datastore, Dataset, Import, Organization } from '../../types';

const activeStatuses = new Set(['pending', 'running']);

function statusStyles(status: string): string {
    switch (status) {
        case 'succeeded':
            return 'bg-emerald-50 text-emerald-700 dark:bg-emerald-500/10 dark:text-emerald-300';
        case 'failed':
            return 'bg-red-50 text-red-700 dark:bg-red-500/10 dark:text-red-300';
        case 'cancelled':
            return 'bg-zinc-100 text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300';
        default:
            return 'bg-sky-50 text-sky-700 dark:bg-sky-500/10 dark:text-sky-300';
    }
}

export default function Show({
    organization,
    datastore,
    dataset,
    imports,
    targets,
    can_import,
}: {
    organization: Organization;
    datastore: Datastore;
    dataset: Dataset;
    imports: Import[];
    targets: Datastore[];
    can_import: boolean;
}) {
    const hasActiveImport = imports.some((item) => activeStatuses.has(item.status));

    useEffect(() => {
        if (!hasActiveImport) {
            return;
        }

        const timer = window.setInterval(() => {
            router.reload({ only: ['imports'] });
        }, 3000);

        return () => window.clearInterval(timer);
    }, [hasActiveImport]);

    return (
        <AppLayout title={dataset.name}>
            <PageHeader
                title={dataset.name}
                description={`${dataset.kind} dataset from ${datastore.name}`}
                actions={
                    <>
                        <Link
                            href={`/organizations/${organization.id}/datastores/${datastore.id}`}
                            className={buttonSecondary}
                        >
                            Back to datastore
                        </Link>
                    </>
                }
            />

            <div className="grid gap-6 lg:grid-cols-3">
                <div className="space-y-6 lg:col-span-2">
                    <Card>
                        <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Metadata</SectionTitle>
                        </div>
                        <dl className="grid gap-4 p-5 sm:grid-cols-2">
                            <Detail label="Source">
                                {dataset.source.type === 'postgis'
                                    ? `${dataset.source.schema}.${dataset.source.table}`
                                    : (dataset.source.layer ?? datastore.file_name ?? 'File')}
                            </Detail>
                            <Detail label="Geometry">{dataset.geometry_type ?? '—'}</Detail>
                            <Detail label="Features">
                                {dataset.feature_count !== null ? dataset.feature_count.toLocaleString() : '—'}
                            </Detail>
                            <Detail label="SRID">{dataset.srid ? `EPSG:${dataset.srid}` : '—'}</Detail>
                            <Detail label="Extent">
                                {dataset.extent ? dataset.extent.map((value) => value.toFixed(4)).join(', ') : '—'}
                            </Detail>
                            <Detail label="Attributes">{dataset.attributes.length}</Detail>
                            {dataset.raster && (
                                <>
                                    <Detail label="Raster size">
                                        {dataset.raster.width.toLocaleString()} ×{' '}
                                        {dataset.raster.height.toLocaleString()}
                                    </Detail>
                                    <Detail label="Bands">{dataset.raster.bands.length}</Detail>
                                    <Detail label="Driver">
                                        {dataset.raster.driver || '-'}
                                        {dataset.raster.cloud_optimized ? ' (COG)' : ''}
                                    </Detail>
                                    <Detail label="Geotransform">
                                        {dataset.raster.geo_transform
                                            ? dataset.raster.geo_transform.map((value) => value.toFixed(4)).join(', ')
                                            : '-'}
                                    </Detail>
                                </>
                            )}
                        </dl>

                        {dataset.crs_wkt && (
                            <details className="border-t border-zinc-200 px-5 py-4 dark:border-zinc-800">
                                <summary className="cursor-pointer text-sm font-medium text-zinc-700 dark:text-zinc-300">
                                    Coordinate reference system
                                </summary>
                                <pre className="mt-2 max-h-48 overflow-auto rounded-lg bg-zinc-50 p-3 text-xs text-zinc-600 dark:bg-zinc-950 dark:text-zinc-400">
                                    {dataset.crs_wkt}
                                </pre>
                            </details>
                        )}
                    </Card>

                    {dataset.attributes.length > 0 && (
                        <Card>
                            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                                <SectionTitle>Attributes</SectionTitle>
                            </div>
                            <table className="w-full text-left text-sm">
                                <thead className="bg-zinc-50 text-xs text-zinc-500 uppercase dark:bg-zinc-950 dark:text-zinc-400">
                                    <tr>
                                        <th className="px-5 py-2 font-medium">Column</th>
                                        <th className="px-5 py-2 font-medium">Type</th>
                                        <th className="px-5 py-2 font-medium">Nullable</th>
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
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </Card>
                    )}

                    <Card>
                        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Import history</SectionTitle>
                            {hasActiveImport && (
                                <span className="text-xs text-sky-600 dark:text-sky-400">Refreshing…</span>
                            )}
                        </div>

                        {imports.length === 0 ? (
                            <div className="p-5">
                                <EmptyState>This dataset has not been imported yet.</EmptyState>
                            </div>
                        ) : (
                            <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                                {imports.map((item) => (
                                    <ImportRow
                                        key={item.id}
                                        organization={organization}
                                        importItem={item}
                                        canCancel={can_import}
                                    />
                                ))}
                            </ul>
                        )}
                    </Card>
                </div>

                <div className="space-y-6">
                    {can_import ? (
                        <ImportForm organization={organization} dataset={dataset} targets={targets} />
                    ) : (
                        <Card className="p-5 text-sm text-zinc-500 dark:text-zinc-400">
                            {dataset.kind !== 'vector'
                                ? 'Raster datasets cannot be imported into PostGIS in this phase.'
                                : targets.length === 0
                                  ? 'Add a PostGIS datastore before importing this dataset.'
                                  : 'Only organization administrators can import datasets.'}
                        </Card>
                    )}
                </div>
            </div>
        </AppLayout>
    );
}

function Detail({ label, children }: { label: string; children: React.ReactNode }) {
    return (
        <div>
            <dt className="text-xs font-medium text-zinc-500 uppercase dark:text-zinc-400">{label}</dt>
            <dd className="mt-1 text-sm text-zinc-900 dark:text-zinc-100">{children}</dd>
        </div>
    );
}

function ImportForm({
    organization,
    dataset,
    targets,
}: {
    organization: Organization;
    dataset: Dataset;
    targets: Datastore[];
}) {
    const table = dataset.name
        .toLowerCase()
        .replace(/[^a-z0-9_]+/g, '_')
        .replace(/^[^a-z_]+/, '_')
        .slice(0, 63);

    const form = useForm({
        target_datastore_id: String(targets[0]?.id ?? ''),
        target_schema: 'public',
        target_table: table,
    });

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        form.transform((data) => ({
            ...data,
            target_datastore_id: Number(data.target_datastore_id),
            target_schema: data.target_schema.trim() === '' ? null : data.target_schema,
            target_table: data.target_table.trim() === '' ? null : data.target_table,
        }));

        form.post(`/organizations/${organization.id}/datasets/${dataset.id}/imports`, {
            preserveScroll: true,
        });
    }

    return (
        <Card>
            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                <SectionTitle>Import to PostGIS</SectionTitle>
            </div>

            <form onSubmit={submit} className="space-y-4 p-5">
                <div>
                    <label htmlFor="import-target" className={labelClass}>
                        Target datastore
                    </label>
                    <select
                        id="import-target"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.target_datastore_id}
                        onChange={(event) => form.setData('target_datastore_id', event.target.value)}
                    >
                        {targets.map((target) => (
                            <option key={target.id} value={target.id}>
                                {target.name}
                            </option>
                        ))}
                    </select>
                    <FieldError message={form.errors.target_datastore_id} />
                </div>

                <div>
                    <label htmlFor="import-schema" className={labelClass}>
                        Schema
                    </label>
                    <input
                        id="import-schema"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.target_schema}
                        onChange={(event) => form.setData('target_schema', event.target.value)}
                    />
                    <FieldError message={form.errors.target_schema} />
                </div>

                <div>
                    <label htmlFor="import-table" className={labelClass}>
                        Table
                    </label>
                    <input
                        id="import-table"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.target_table}
                        onChange={(event) => form.setData('target_table', event.target.value)}
                    />
                    <FieldError message={form.errors.target_table} />
                </div>

                <p className="text-xs text-zinc-500 dark:text-zinc-400">
                    Re-importing replaces the target table so the import can be retried safely.
                </p>

                <button type="submit" disabled={form.processing} className={buttonPrimary}>
                    {form.processing ? 'Queueing…' : 'Start import'}
                </button>
            </form>
        </Card>
    );
}

function ImportRow({
    organization,
    importItem,
    canCancel,
}: {
    organization: Organization;
    importItem: Import;
    canCancel: boolean;
}) {
    function cancel() {
        if (confirm('Cancel this import? The partial target table will remain.')) {
            router.post(
                `/organizations/${organization.id}/imports/${importItem.id}/cancellations`,
                {},
                { preserveScroll: true },
            );
        }
    }

    return (
        <li className="px-5 py-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                    <p className="text-sm font-medium text-zinc-900 dark:text-zinc-100">
                        {importItem.target_schema}.{importItem.target_table}
                    </p>
                    <p className="text-xs text-zinc-500 dark:text-zinc-400">
                        Created {formatDate(importItem.created_at)}
                        {importItem.finished_at ? ` · finished ${formatDate(importItem.finished_at)}` : ''}
                    </p>
                </div>

                <div className="flex items-center gap-3">
                    <span
                        className={`rounded-full px-2 py-0.5 text-xs font-medium capitalize ${statusStyles(importItem.status)}`}
                    >
                        {importItem.status}
                    </span>
                    {canCancel && activeStatuses.has(importItem.status) && (
                        <button type="button" onClick={cancel} className={buttonDanger}>
                            Cancel
                        </button>
                    )}
                </div>
            </div>

            <div className="mt-3 h-2 overflow-hidden rounded-full bg-zinc-100 dark:bg-zinc-800">
                <div
                    className={`h-full transition-all ${
                        importItem.status === 'failed'
                            ? 'bg-red-500'
                            : importItem.status === 'cancelled'
                              ? 'bg-zinc-400'
                              : 'bg-indigo-500'
                    }`}
                    style={{ width: `${Math.min(100, Math.max(0, importItem.progress))}%` }}
                />
            </div>

            {importItem.error && <p className="mt-2 text-sm text-red-600 dark:text-red-400">{importItem.error}</p>}
        </li>
    );
}
