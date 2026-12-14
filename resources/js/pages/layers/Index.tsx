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
import type { Dataset, Layer, Organization } from '../../types';

function statusBadge(layer: Layer): { label: string; className: string } {
    if (!layer.enabled) {
        return {
            label: 'Disabled',
            className: 'bg-zinc-100 text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300',
        };
    }

    if (layer.published_at) {
        return {
            label: 'Published',
            className: 'bg-emerald-50 text-emerald-700 dark:bg-emerald-500/10 dark:text-emerald-300',
        };
    }

    return {
        label: 'Draft',
        className: 'bg-amber-50 text-amber-700 dark:bg-amber-500/10 dark:text-amber-300',
    };
}

export default function Index({
    organization,
    layers,
    datasets,
    can_manage,
}: {
    organization: Organization;
    layers: Layer[];
    datasets: Dataset[];
    can_manage: boolean;
}) {
    const datasetNames = new Map(datasets.map((dataset) => [dataset.id, dataset.name]));

    return (
        <AppLayout title={`${organization.name} layers`}>
            <PageHeader
                title="Layers"
                description={`Published views of datasets in ${organization.name}.`}
                actions={
                    <Link href={`/organizations/${organization.id}`} className={buttonSecondary}>
                        Back to organization
                    </Link>
                }
            />

            <div className="grid gap-6 lg:grid-cols-3">
                <Card className="lg:col-span-2">
                    <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                        <SectionTitle>Layer registry</SectionTitle>
                        <span className="text-sm text-zinc-500 dark:text-zinc-400">{layers.length}</span>
                    </div>

                    {layers.length === 0 ? (
                        <div className="p-5">
                            <EmptyState>
                                No layers yet.
                                {can_manage
                                    ? ' Create one from a vector dataset.'
                                    : ' An administrator can create one.'}
                            </EmptyState>
                        </div>
                    ) : (
                        <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                            {layers.map((layer) => {
                                const status = statusBadge(layer);

                                return (
                                    <li key={layer.id} className="px-5 py-4">
                                        <div className="flex flex-wrap items-center justify-between gap-3">
                                            <div>
                                                <Link
                                                    href={`/organizations/${organization.id}/layers/${layer.public_id}`}
                                                    className="font-medium text-zinc-900 hover:text-indigo-600 dark:text-zinc-100 dark:hover:text-indigo-400"
                                                >
                                                    {layer.title}
                                                </Link>
                                                <p className="text-sm text-zinc-500 dark:text-zinc-400">
                                                    {layer.name} · {datasetNames.get(layer.dataset_id) ?? 'Dataset'}
                                                </p>
                                            </div>

                                            <div className="flex items-center gap-2">
                                                <span
                                                    className={`rounded-full px-2 py-0.5 text-xs font-medium ${status.className}`}
                                                >
                                                    {status.label}
                                                </span>
                                                <Link
                                                    href={`/organizations/${organization.id}/layers/${layer.public_id}/preview`}
                                                    className={buttonSecondary}
                                                >
                                                    Preview
                                                </Link>
                                            </div>
                                        </div>
                                    </li>
                                );
                            })}
                        </ul>
                    )}
                </Card>

                <div className="space-y-6">
                    {can_manage ? (
                        <CreateLayerForm organization={organization} datasets={datasets} />
                    ) : (
                        <Card className="p-5 text-sm text-zinc-500 dark:text-zinc-400">
                            Only organization administrators can create layers.
                        </Card>
                    )}
                </div>
            </div>
        </AppLayout>
    );
}

function CreateLayerForm({ organization, datasets }: { organization: Organization; datasets: Dataset[] }) {
    const firstDataset = datasets[0];

    const form = useForm({
        dataset_id: String(firstDataset?.id ?? ''),
        name: firstDataset ? slugify(firstDataset.name) : '',
        title: firstDataset?.name ?? '',
    });

    function selectDataset(id: string) {
        const dataset = datasets.find((candidate) => String(candidate.id) === id);

        form.setData((data) => ({
            ...data,
            dataset_id: id,
            name: dataset ? slugify(dataset.name) : data.name,
            title: dataset && data.title === '' ? dataset.name : data.title,
        }));
    }

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        form.transform((data) => ({
            ...data,
            dataset_id: Number(data.dataset_id),
        }));

        form.post(`/organizations/${organization.id}/layers`);
    }

    return (
        <Card>
            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                <SectionTitle>Create a layer</SectionTitle>
            </div>

            {datasets.length === 0 ? (
                <div className="p-5">
                    <EmptyState>Add a datastore and discover a vector dataset first.</EmptyState>
                </div>
            ) : (
                <form onSubmit={submit} className="space-y-4 p-5">
                    <div>
                        <label htmlFor="layer-dataset" className={labelClass}>
                            Dataset
                        </label>
                        <select
                            id="layer-dataset"
                            className={`mt-1.5 ${inputClass}`}
                            value={form.data.dataset_id}
                            onChange={(event) => selectDataset(event.target.value)}
                        >
                            {datasets.map((dataset) => (
                                <option key={dataset.id} value={dataset.id}>
                                    {dataset.name}
                                </option>
                            ))}
                        </select>
                        <FieldError message={form.errors.dataset_id} />
                    </div>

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
                        <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                            Used as the stable collection identifier.
                        </p>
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

                    <button type="submit" disabled={form.processing} className={buttonPrimary}>
                        {form.processing ? 'Creating…' : 'Create layer'}
                    </button>
                </form>
            )}
        </Card>
    );
}

function slugify(value: string): string {
    return value
        .trim()
        .toLowerCase()
        .replace(/[^a-z0-9_-]+/g, '_')
        .replace(/^[^a-z_]+/, 'layer_')
        .slice(0, 63);
}
