import { Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import AppLayout from '../../components/AppLayout';
import {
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
import type { Datastore, Organization } from '../../types';

export default function Index({
    organization,
    datastores,
    can_manage,
}: {
    organization: Organization;
    datastores: Datastore[];
    can_manage: boolean;
}) {
    return (
        <AppLayout title={`${organization.name} datastores`}>
            <PageHeader
                title="Datastores"
                description={`PostGIS servers and uploaded files owned by ${organization.name}.`}
                actions={
                    <Link href={`/organizations/${organization.id}`} className={buttonSecondary}>
                        Back to organization
                    </Link>
                }
            />

            <div className="grid gap-6 lg:grid-cols-3">
                <Card className="lg:col-span-2">
                    <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                        <SectionTitle>Connections and files</SectionTitle>
                        <span className="text-sm text-zinc-500 dark:text-zinc-400">{datastores.length}</span>
                    </div>

                    {datastores.length === 0 ? (
                        <div className="p-5">
                            <EmptyState>
                                No datastores yet.
                                {can_manage
                                    ? ' Add a PostGIS connection or upload a file.'
                                    : ' An administrator can add one.'}
                            </EmptyState>
                        </div>
                    ) : (
                        <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                            {datastores.map((datastore) => (
                                <li key={datastore.id} className="px-5 py-4">
                                    <div className="flex items-center justify-between gap-4">
                                        <Link
                                            href={`/organizations/${organization.id}/datastores/${datastore.id}`}
                                            className="font-medium text-zinc-900 hover:text-indigo-600 dark:text-zinc-100 dark:hover:text-indigo-400"
                                        >
                                            {datastore.name}
                                        </Link>
                                        <span className="rounded-full bg-zinc-100 px-2 py-0.5 text-xs font-medium text-zinc-600 capitalize dark:bg-zinc-800 dark:text-zinc-300">
                                            {datastore.kind === 'postgis'
                                                ? 'PostGIS'
                                                : (datastore.file_format ?? 'file')}
                                        </span>
                                    </div>
                                    <p className="text-sm text-zinc-500 dark:text-zinc-400">
                                        {datastore.kind === 'file'
                                            ? (datastore.file_name ?? 'Stored file')
                                            : `Tested ${datastore.last_tested_at ? formatDate(datastore.last_tested_at) : 'never'}`}
                                    </p>
                                    {datastore.last_error && (
                                        <p className="mt-1 text-sm text-red-600 dark:text-red-400">
                                            {datastore.last_error}
                                        </p>
                                    )}
                                </li>
                            ))}
                        </ul>
                    )}
                </Card>

                {can_manage ? (
                    <div className="space-y-6">
                        <PostgisForm organization={organization} />
                        <FileForm organization={organization} />
                    </div>
                ) : (
                    <Card className="h-fit p-5 text-sm text-zinc-500 dark:text-zinc-400">
                        Only organization administrators can manage datastores.
                    </Card>
                )}
            </div>
        </AppLayout>
    );
}

function PostgisForm({ organization }: { organization: Organization }) {
    const form = useForm({
        name: '',
        host: '127.0.0.1',
        port: '5432',
        database: '',
        username: '',
        password: '',
        ssl_mode: '',
    });

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        form.transform((data) => ({
            ...data,
            port: data.port.trim() === '' ? null : Number(data.port),
            ssl_mode: data.ssl_mode.trim() === '' ? null : data.ssl_mode,
        }));

        form.post(`/organizations/${organization.id}/datastores`, {
            onSuccess: () => form.reset('name', 'database', 'username', 'password'),
        });
    }

    return (
        <Card>
            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                <SectionTitle>Connect PostGIS</SectionTitle>
            </div>

            <form onSubmit={submit} className="space-y-4 p-5">
                <div>
                    <label className={labelClass} htmlFor="datastore-name">
                        Name
                    </label>
                    <input
                        id="datastore-name"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.name}
                        onChange={(event) => form.setData('name', event.target.value)}
                        placeholder="Reporting PostGIS"
                        required
                    />
                    <FieldError message={form.errors.name} />
                </div>

                <div className="grid grid-cols-3 gap-3">
                    <div className="col-span-2">
                        <label className={labelClass} htmlFor="datastore-host">
                            Host
                        </label>
                        <input
                            id="datastore-host"
                            className={`mt-1.5 ${inputClass}`}
                            value={form.data.host}
                            onChange={(event) => form.setData('host', event.target.value)}
                            required
                        />
                        <FieldError message={form.errors.host} />
                    </div>
                    <div>
                        <label className={labelClass} htmlFor="datastore-port">
                            Port
                        </label>
                        <input
                            id="datastore-port"
                            inputMode="numeric"
                            className={`mt-1.5 ${inputClass}`}
                            value={form.data.port}
                            onChange={(event) => form.setData('port', event.target.value)}
                        />
                        <FieldError message={form.errors.port} />
                    </div>
                </div>

                <div>
                    <label className={labelClass} htmlFor="datastore-database">
                        Database
                    </label>
                    <input
                        id="datastore-database"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.database}
                        onChange={(event) => form.setData('database', event.target.value)}
                        required
                    />
                    <FieldError message={form.errors.database} />
                </div>

                <div>
                    <label className={labelClass} htmlFor="datastore-username">
                        Username
                    </label>
                    <input
                        id="datastore-username"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.username}
                        onChange={(event) => form.setData('username', event.target.value)}
                        required
                    />
                    <FieldError message={form.errors.username} />
                </div>

                <div>
                    <label className={labelClass} htmlFor="datastore-password">
                        Password
                    </label>
                    <input
                        id="datastore-password"
                        type="password"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.password}
                        onChange={(event) => form.setData('password', event.target.value)}
                        required
                    />
                    <FieldError message={form.errors.password} />
                </div>

                <div>
                    <label className={labelClass} htmlFor="datastore-ssl">
                        SSL mode
                    </label>
                    <select
                        id="datastore-ssl"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.ssl_mode}
                        onChange={(event) => form.setData('ssl_mode', event.target.value)}
                    >
                        <option value="">Default</option>
                        <option value="disable">Disable</option>
                        <option value="allow">Allow</option>
                        <option value="require">Require</option>
                        <option value="verify_ca">Verify CA</option>
                        <option value="verify_full">Verify full</option>
                    </select>
                    <FieldError message={form.errors.ssl_mode} />
                </div>

                <button type="submit" disabled={form.processing} className={buttonPrimary}>
                    {form.processing ? 'Connecting…' : 'Connect and discover'}
                </button>
            </form>
        </Card>
    );
}

function FileForm({ organization }: { organization: Organization }) {
    const form = useForm<{ name: string; file: File | null }>({
        name: '',
        file: null,
    });

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        form.post(`/organizations/${organization.id}/datastores/files`, {
            forceFormData: true,
            onSuccess: () => form.reset(),
        });
    }

    return (
        <Card>
            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                <SectionTitle>Upload a file</SectionTitle>
            </div>

            <form onSubmit={submit} className="space-y-4 p-5">
                <div>
                    <label className={labelClass} htmlFor="file-name">
                        Name
                    </label>
                    <input
                        id="file-name"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.name}
                        onChange={(event) => form.setData('name', event.target.value)}
                        placeholder="City parcels"
                        required
                    />
                    <FieldError message={form.errors.name} />
                </div>

                <div>
                    <label className={labelClass} htmlFor="file-upload">
                        File
                    </label>
                    <input
                        id="file-upload"
                        type="file"
                        accept=".geojson,.json,.gpkg,.shp,.zip,.tif,.tiff"
                        className={`mt-1.5 ${inputClass}`}
                        onChange={(event) => form.setData('file', event.target.files?.[0] ?? null)}
                        required
                    />
                    <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                        GeoJSON, GeoPackage, Shapefile, or GeoTIFF. Large files upload up to 512 MB.
                    </p>
                    <FieldError message={form.errors.file} />
                </div>

                <button type="submit" disabled={form.processing} className={buttonPrimary}>
                    {form.processing ? 'Uploading…' : 'Upload and inspect'}
                </button>
            </form>
        </Card>
    );
}
