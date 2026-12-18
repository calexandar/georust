import { Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import AppLayout from '../../components/AppLayout';
import StyleEditor, { builtinDefinition, StyleValidationHint } from '../../components/StyleEditor';
import StylePreview from '../../components/StylePreview';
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
import type { Layer, Organization, Style } from '../../types';

export default function Index({
    organization,
    styles,
    layers,
    can_manage,
}: {
    organization: Organization;
    styles: Style[];
    layers: Layer[];
    can_manage: boolean;
}) {
    return (
        <AppLayout title={`${organization.name} styles`}>
            <PageHeader
                title="Styles"
                description={`Reusable cartography for layers in ${organization.name}.`}
                actions={
                    <Link href={`/organizations/${organization.id}`} className={buttonSecondary}>
                        Back to organization
                    </Link>
                }
            />

            <div className="grid gap-6 lg:grid-cols-3">
                <div className="space-y-6 lg:col-span-2">
                    <Card>
                        <div className="flex items-center justify-between border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Style registry</SectionTitle>
                            <span className="text-sm text-zinc-500 dark:text-zinc-400">{styles.length}</span>
                        </div>

                        {styles.length === 0 ? (
                            <div className="p-5">
                                <EmptyState>
                                    No styles yet.
                                    {can_manage
                                        ? ' Create one using the editor or import an SLD document.'
                                        : ' An administrator can create one.'}
                                </EmptyState>
                            </div>
                        ) : (
                            <ul className="divide-y divide-zinc-200 dark:divide-zinc-800">
                                {styles.map((style) => (
                                    <li key={style.id} className="px-5 py-4">
                                        <div className="flex flex-wrap items-start justify-between gap-3">
                                            <div>
                                                <Link
                                                    href={`/organizations/${organization.id}/styles/${style.public_id}`}
                                                    className="font-medium text-zinc-900 hover:text-indigo-600 dark:text-zinc-100 dark:hover:text-indigo-400"
                                                >
                                                    {style.title}
                                                </Link>
                                                <p className="text-sm text-zinc-500 dark:text-zinc-400">
                                                    {style.name} · {style.definition.rules.length}{' '}
                                                    {style.definition.rules.length === 1 ? 'rule' : 'rules'} · version{' '}
                                                    {style.version}
                                                </p>
                                                {style.description && (
                                                    <p className="mt-1 text-sm text-zinc-600 dark:text-zinc-300">
                                                        {style.description}
                                                    </p>
                                                )}
                                            </div>
                                            <div className="text-right text-xs text-zinc-500 dark:text-zinc-400">
                                                <p>Updated {formatDate(style.updated_at)}</p>
                                                <Link
                                                    href={`/organizations/${organization.id}/styles/${style.public_id}`}
                                                    className="mt-2 inline-block font-medium text-indigo-600 hover:text-indigo-500 dark:text-indigo-400"
                                                >
                                                    Edit
                                                </Link>
                                            </div>
                                        </div>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </Card>

                    {can_manage && <CreateStyleForm organization={organization} layers={layers} />}
                </div>

                <div className="space-y-6">
                    {can_manage ? (
                        <ImportSldForm organization={organization} />
                    ) : (
                        <Card className="p-5 text-sm text-zinc-500 dark:text-zinc-400">
                            Only organization administrators can create or import styles.
                        </Card>
                    )}
                </div>
            </div>
        </AppLayout>
    );
}

function CreateStyleForm({ organization, layers }: { organization: Organization; layers: Layer[] }) {
    const form = useForm({
        name: '',
        title: '',
        description: '',
        definition: builtinDefinition(),
    });

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        form.transform((data) => ({
            ...data,
            description: data.description.trim() === '' ? null : data.description,
        }));

        form.post(`/organizations/${organization.id}/styles`, {
            onSuccess: () => form.reset(),
        });
    }

    return (
        <Card>
            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                <SectionTitle>Create a style</SectionTitle>
            </div>
            <form onSubmit={submit} className="space-y-4 p-5">
                <div className="grid gap-4 sm:grid-cols-2">
                    <div>
                        <label htmlFor="style-name" className={labelClass}>
                            Name
                        </label>
                        <input
                            id="style-name"
                            className={`mt-1.5 ${inputClass}`}
                            value={form.data.name}
                            onChange={(event) => form.setData('name', event.target.value)}
                            placeholder="roads"
                        />
                        <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                            Stable identifier used by WMS STYLES.
                        </p>
                        <FieldError message={form.errors.name} />
                    </div>
                    <div>
                        <label htmlFor="style-title" className={labelClass}>
                            Title
                        </label>
                        <input
                            id="style-title"
                            className={`mt-1.5 ${inputClass}`}
                            value={form.data.title}
                            onChange={(event) => form.setData('title', event.target.value)}
                            placeholder="Road network"
                        />
                        <FieldError message={form.errors.title} />
                    </div>
                </div>

                <div>
                    <label htmlFor="style-description" className={labelClass}>
                        Description
                    </label>
                    <textarea
                        id="style-description"
                        rows={2}
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.description}
                        onChange={(event) => form.setData('description', event.target.value)}
                    />
                    <FieldError message={form.errors.description} />
                </div>

                <div>
                    <span className={labelClass}>Rules and symbolizers</span>
                    <div className="mt-2">
                        <StyleEditor
                            definition={form.data.definition}
                            onChange={(definition) => form.setData('definition', definition)}
                        />
                    </div>
                    <FieldError message={form.errors.definition} />
                    <StyleValidationHint />
                </div>

                <StylePreview
                    previewUrl={`/organizations/${organization.id}/styles/preview`}
                    definition={form.data.definition}
                    layers={layers}
                />

                <button type="submit" disabled={form.processing} className={buttonPrimary}>
                    {form.processing ? 'Creating…' : 'Create style'}
                </button>
            </form>
        </Card>
    );
}

function ImportSldForm({ organization }: { organization: Organization }) {
    const form = useForm({
        name: '',
        title: '',
        description: '',
        xml: '',
    });

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        form.transform((data) => ({
            ...data,
            description: data.description.trim() === '' ? null : data.description,
        }));

        form.post(`/organizations/${organization.id}/styles/import-sld`, {
            onSuccess: () => form.reset(),
        });
    }

    return (
        <Card>
            <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                <SectionTitle>Import SLD</SectionTitle>
            </div>
            <form onSubmit={submit} className="space-y-4 p-5">
                <div>
                    <label htmlFor="sld-name" className={labelClass}>
                        Name
                    </label>
                    <input
                        id="sld-name"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.name}
                        onChange={(event) => form.setData('name', event.target.value)}
                    />
                    <FieldError message={form.errors.name} />
                </div>
                <div>
                    <label htmlFor="sld-title" className={labelClass}>
                        Title
                    </label>
                    <input
                        id="sld-title"
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.title}
                        onChange={(event) => form.setData('title', event.target.value)}
                    />
                    <FieldError message={form.errors.title} />
                </div>
                <div>
                    <label htmlFor="sld-description" className={labelClass}>
                        Description
                    </label>
                    <textarea
                        id="sld-description"
                        rows={2}
                        className={`mt-1.5 ${inputClass}`}
                        value={form.data.description}
                        onChange={(event) => form.setData('description', event.target.value)}
                    />
                    <FieldError message={form.errors.description} />
                </div>
                <div>
                    <label htmlFor="sld-xml" className={labelClass}>
                        SLD document
                    </label>
                    <textarea
                        id="sld-xml"
                        rows={8}
                        className={`mt-1.5 font-mono text-xs ${inputClass}`}
                        value={form.data.xml}
                        onChange={(event) => form.setData('xml', event.target.value)}
                        placeholder="<?xml version=&quot;1.0&quot;?><StyledLayerDescriptor …>"
                    />
                    <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                        Supports one user layer and style, rules, scale ranges, AND-only filters, point/line/polygon
                        marks, and text labels. Unsupported SLD is rejected.
                    </p>
                    <FieldError message={form.errors.xml} />
                </div>
                <button type="submit" disabled={form.processing} className={buttonPrimary}>
                    {form.processing ? 'Importing…' : 'Import SLD'}
                </button>
            </form>
        </Card>
    );
}
