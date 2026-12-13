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
import type { Datastore, Dataset, Import, Organization } from '../../types';

export default function Show({
    organization,
    datastore,
    datasets,
    imports,
    can_manage,
}: {
    organization: Organization;
    datastore: Datastore;
    datasets: Dataset[];
    imports: Import[];
    can_manage: boolean;
}) {
    const rename = useForm({ name: datastore.name });
    const base = `/organizations/${organization.id}/datastores/${datastore.id}`;

    function updateName(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        rename.patch(base, { preserveScroll: true });
    }

    function testConnection() {
        router.post(`${base}/connection-tests`, {}, { preserveScroll: true });
    }

    function discover() {
        router.post(`${base}/discoveries`, {}, { preserveScroll: true });
    }

    function destroyDatastore() {
        if (confirm(`Delete "${datastore.name}" and its datasets? This cannot be undone.`)) {
            router.delete(base);
        }
    }

    return (
        <AppLayout title={datastore.name}>
            <PageHeader
                title={datastore.name}
                description={
                    datastore.kind === 'postgis'
                        ? 'PostGIS connection'
                        : `${datastore.file_format ?? 'File'} · ${datastore.file_name ?? 'stored file'}`
                }
                actions={
                    <>
                        <Link href={`/organizations/${organization.id}/datastores`} className={buttonSecondary}>
                            All datastores
                        </Link>
                        {can_manage && (
                            <>
                                <button type="button" onClick={testConnection} className={buttonSecondary}>
                                    Test connection
                                </button>
                                <button type="button" onClick={discover} className={buttonSecondary}>
                                    Run discovery
                                </button>
                                <button type="button" onClick={destroyDatastore} className={buttonDanger}>
                                    Delete
                                </button>
                            </>
                        )}
                    </>
                }
            />

            {datastore.last_error && (
                <Card className="mb-6 border-red-200 dark:border-red-900/60">
                    <div className="p-4 text-sm text-red-700 dark:text-red-300">{datastore.last_error}</div>
                </Card>
            )}

            <div className="grid gap-6 lg:grid-cols-3">
                <div className="space-y-6 lg:col-span-2">
                    <Card>
                        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Datasets</SectionTitle>
                            <span className="text-sm text-zinc-500 dark:text-zinc-400">{datasets.length}</span>
                        </div>

                        {datasets.length === 0 ? (
                            <div className="p-5">
                                <EmptyState>
                                    No datasets discovered yet.
                                    {can_manage && datastore.last_error
                                        ? ' Fix the connection, then run discovery again.'
                                        : ''}
                                </EmptyState>
                            </div>
                        ) : (
                            <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                                {datasets.map((dataset) => (
                                    <li key={dataset.id} className="px-5 py-4">
                                        <div className="flex items-center justify-between gap-4">
                                            <Link
                                                href={`/organizations/${organization.id}/datasets/${dataset.id}`}
                                                className="font-medium text-zinc-900 hover:text-indigo-600 dark:text-zinc-100 dark:hover:text-indigo-400"
                                            >
                                                {dataset.name}
                                            </Link>
                                            <span className="text-xs text-zinc-500 uppercase dark:text-zinc-400">
                                                {dataset.kind}
                                            </span>
                                        </div>
                                        <p className="mt-1 text-sm text-zinc-500 dark:text-zinc-400">
                                            {dataset.geometry_type ?? (dataset.raster ? 'Raster' : 'Unknown geometry')}
                                            {dataset.feature_count !== null
                                                ? ` · ${dataset.feature_count.toLocaleString()} features`
                                                : ''}
                                            {dataset.srid ? ` · EPSG:${dataset.srid}` : ''}
                                        </p>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </Card>

                    <Card>
                        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Imports into this datastore</SectionTitle>
                            <span className="text-sm text-zinc-500 dark:text-zinc-400">{imports.length}</span>
                        </div>

                        {imports.length === 0 ? (
                            <div className="p-5">
                                <EmptyState>No imports target this datastore yet.</EmptyState>
                            </div>
                        ) : (
                            <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                                {imports.map((item) => (
                                    <li key={item.id} className="flex items-center justify-between gap-4 px-5 py-3">
                                        <div>
                                            <p className="text-sm font-medium text-zinc-900 dark:text-zinc-100">
                                                {item.target_schema}.{item.target_table}
                                            </p>
                                            <p className="text-xs text-zinc-500 dark:text-zinc-400">
                                                {item.status} · {item.progress}% · created {formatDate(item.created_at)}
                                            </p>
                                            {item.error && (
                                                <p className="text-xs text-red-600 dark:text-red-400">{item.error}</p>
                                            )}
                                        </div>
                                        <span className="text-xs text-zinc-500 dark:text-zinc-400">#{item.id}</span>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </Card>
                </div>

                <div className="space-y-6">
                    <Card>
                        <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Details</SectionTitle>
                        </div>
                        <dl className="space-y-3 p-5 text-sm">
                            <div className="flex justify-between gap-4">
                                <dt className="text-zinc-500 dark:text-zinc-400">Kind</dt>
                                <dd className="capitalize">{datastore.kind}</dd>
                            </div>
                            {datastore.kind === 'file' && (
                                <>
                                    <div className="flex justify-between gap-4">
                                        <dt className="text-zinc-500 dark:text-zinc-400">File</dt>
                                        <dd className="truncate">{datastore.file_name}</dd>
                                    </div>
                                    <div className="flex justify-between gap-4">
                                        <dt className="text-zinc-500 dark:text-zinc-400">Format</dt>
                                        <dd>{datastore.file_format}</dd>
                                    </div>
                                </>
                            )}
                            <div className="flex justify-between gap-4">
                                <dt className="text-zinc-500 dark:text-zinc-400">Last tested</dt>
                                <dd>{datastore.last_tested_at ? formatDate(datastore.last_tested_at) : 'Never'}</dd>
                            </div>
                            <div className="flex justify-between gap-4">
                                <dt className="text-zinc-500 dark:text-zinc-400">Created</dt>
                                <dd>{formatDate(datastore.created_at)}</dd>
                            </div>
                        </dl>
                    </Card>

                    {can_manage && (
                        <Card>
                            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                                <SectionTitle>Rename</SectionTitle>
                            </div>
                            <form onSubmit={updateName} className="space-y-4 p-5">
                                <div>
                                    <label htmlFor="datastore-rename" className={labelClass}>
                                        Name
                                    </label>
                                    <input
                                        id="datastore-rename"
                                        className={`mt-1.5 ${inputClass}`}
                                        value={rename.data.name}
                                        onChange={(event) => rename.setData('name', event.target.value)}
                                        required
                                    />
                                    <FieldError message={rename.errors.name} />
                                </div>
                                <button type="submit" disabled={rename.processing} className={buttonPrimary}>
                                    {rename.processing ? 'Saving…' : 'Save name'}
                                </button>
                            </form>
                        </Card>
                    )}
                </div>
            </div>
        </AppLayout>
    );
}
