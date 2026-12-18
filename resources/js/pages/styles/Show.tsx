import { Link, router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import AppLayout from '../../components/AppLayout';
import StyleEditor, { StyleValidationHint } from '../../components/StyleEditor';
import StylePreview from '../../components/StylePreview';
import {
    buttonDanger,
    buttonPrimary,
    buttonSecondary,
    Card,
    FieldError,
    inputClass,
    labelClass,
    PageHeader,
    SectionTitle,
} from '../../components/ui';
import { formatDate } from '../../format';
import type { Layer, Organization, Style, StyleVersion } from '../../types';

export default function Show({
    organization,
    style,
    versions,
    layers,
    can_manage,
}: {
    organization: Organization;
    style: Style;
    versions: StyleVersion[];
    layers: Layer[];
    can_manage: boolean;
}) {
    const styleUrl = `/organizations/${organization.id}/styles/${style.public_id}`;
    const form = useForm({
        name: style.name,
        title: style.title,
        description: style.description ?? '',
        definition: style.definition,
    });

    function submit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        form.transform((data) => ({
            ...data,
            description: data.description.trim() === '' ? null : data.description,
        }));

        form.patch(styleUrl, { preserveScroll: true });
    }

    function destroy() {
        if (confirm(`Delete the style “${style.title}”? Layers using it will fall back to the built-in style.`)) {
            router.delete(styleUrl);
        }
    }

    return (
        <AppLayout title={style.title}>
            <PageHeader
                title={style.title}
                description={`${style.name} · version ${style.version}`}
                actions={
                    <>
                        <Link href={`/organizations/${organization.id}/styles`} className={buttonSecondary}>
                            All styles
                        </Link>
                        <a href={`${styleUrl}/sld`} className={buttonSecondary}>
                            Export SLD
                        </a>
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
                            <SectionTitle>Style definition</SectionTitle>
                            <span className="text-xs text-zinc-500 dark:text-zinc-400">
                                Updated {formatDate(style.updated_at)}
                            </span>
                        </div>

                        {can_manage ? (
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
                                        />
                                        <p className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                                            Renaming updates layer defaults that reference this style.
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

                                <button type="submit" disabled={form.processing} className={buttonPrimary}>
                                    {form.processing ? 'Saving…' : 'Save new version'}
                                </button>
                            </form>
                        ) : (
                            <div className="space-y-4 p-5">
                                <dl className="grid gap-4 sm:grid-cols-2">
                                    <Detail label="Name">{style.name}</Detail>
                                    <Detail label="Title">{style.title}</Detail>
                                    <Detail label="Description">{style.description ?? '—'}</Detail>
                                    <Detail label="Rules">{style.definition.rules.length}</Detail>
                                </dl>
                                <pre className="max-h-96 overflow-auto rounded-lg bg-zinc-50 p-4 text-xs text-zinc-600 dark:bg-zinc-950 dark:text-zinc-400">
                                    {JSON.stringify(style.definition, null, 2)}
                                </pre>
                            </div>
                        )}
                    </Card>

                    <StylePreview
                        previewUrl={`${styleUrl}/preview`}
                        definition={form.data.definition}
                        layers={layers}
                    />
                </div>

                <div className="space-y-6">
                    <Card>
                        <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Version history</SectionTitle>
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
                                            {JSON.stringify(version.definition, null, 2)}
                                        </pre>
                                    </details>
                                </li>
                            ))}
                        </ul>
                    </Card>

                    <Card className="p-5 text-sm text-zinc-500 dark:text-zinc-400">
                        Styles are selected by name in WMS <code>STYLES</code>. A layer can reference several styles and
                        choose one as its default; requests for an unknown style fail with a service exception.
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
