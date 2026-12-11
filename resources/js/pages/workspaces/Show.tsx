import { Link, router, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';

import AppLayout from '../../components/AppLayout';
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
import type { Organization, Workspace } from '../../types';

export default function Show({
    organization,
    workspace,
    can_manage,
    can_view_organization,
}: {
    organization: Organization;
    workspace: Workspace;
    can_manage: boolean;
    can_view_organization: boolean;
}) {
    const form = useForm({
        name: workspace.name,
        slug: workspace.slug,
        description: workspace.description ?? '',
    });

    function updateWorkspace(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();

        form.transform((data) => ({
            ...data,
            description: data.description.trim() === '' ? null : data.description.trim(),
        }));

        form.patch(`/organizations/${organization.id}/workspaces/${workspace.id}`, { preserveScroll: true });
    }

    function destroyWorkspace() {
        if (confirm(`Delete “${workspace.name}”? This cannot be undone.`)) {
            router.delete(`/organizations/${organization.id}/workspaces/${workspace.id}`);
        }
    }

    return (
        <AppLayout title={workspace.name}>
            <PageHeader
                title={workspace.name}
                description={`${workspace.slug} · ${organization.name}`}
                actions={
                    <>
                        {can_view_organization && (
                            <Link href={`/organizations/${organization.id}`} className={buttonSecondary}>
                                Back to organization
                            </Link>
                        )}
                        {can_manage && (
                            <button type="button" onClick={destroyWorkspace} className={buttonDanger}>
                                Delete workspace
                            </button>
                        )}
                    </>
                }
            />

            <div className="grid gap-6 lg:grid-cols-3">
                <Card className="lg:col-span-2">
                    <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                        <SectionTitle>Details</SectionTitle>
                    </div>

                    <dl className="grid gap-4 p-5 sm:grid-cols-2">
                        <div>
                            <dt className="text-sm text-zinc-500 dark:text-zinc-400">Name</dt>
                            <dd className="mt-1 text-sm font-medium">{workspace.name}</dd>
                        </div>
                        <div>
                            <dt className="text-sm text-zinc-500 dark:text-zinc-400">Slug</dt>
                            <dd className="mt-1 font-mono text-sm">{workspace.slug}</dd>
                        </div>
                        <div>
                            <dt className="text-sm text-zinc-500 dark:text-zinc-400">Organization</dt>
                            <dd className="mt-1 text-sm font-medium">{organization.name}</dd>
                        </div>
                        <div>
                            <dt className="text-sm text-zinc-500 dark:text-zinc-400">Created</dt>
                            <dd className="mt-1 text-sm">{formatDate(workspace.created_at)}</dd>
                        </div>
                        <div className="sm:col-span-2">
                            <dt className="text-sm text-zinc-500 dark:text-zinc-400">Description</dt>
                            <dd className="mt-1 text-sm">
                                {workspace.description ?? (
                                    <span className="text-zinc-400 dark:text-zinc-500">No description yet.</span>
                                )}
                            </dd>
                        </div>
                    </dl>
                </Card>

                {can_manage && (
                    <Card className="h-fit">
                        <div className="border-b border-zinc-200 px-5 py-4 dark:border-zinc-800">
                            <SectionTitle>Edit workspace</SectionTitle>
                        </div>

                        <form onSubmit={updateWorkspace} className="space-y-4 p-5">
                            <div>
                                <label htmlFor="workspace-name" className={labelClass}>
                                    Name
                                </label>
                                <input
                                    id="workspace-name"
                                    type="text"
                                    required
                                    value={form.data.name}
                                    onChange={(event) => form.setData('name', event.target.value)}
                                    className={`mt-1.5 ${inputClass}`}
                                />
                                <FieldError message={form.errors.name} />
                            </div>

                            <div>
                                <label htmlFor="workspace-slug" className={labelClass}>
                                    Slug
                                </label>
                                <input
                                    id="workspace-slug"
                                    type="text"
                                    required
                                    value={form.data.slug}
                                    onChange={(event) => form.setData('slug', event.target.value)}
                                    className={`mt-1.5 ${inputClass}`}
                                />
                                <FieldError message={form.errors.slug} />
                            </div>

                            <div>
                                <label htmlFor="workspace-description" className={labelClass}>
                                    Description
                                </label>
                                <textarea
                                    id="workspace-description"
                                    rows={4}
                                    value={form.data.description}
                                    onChange={(event) => form.setData('description', event.target.value)}
                                    className={`mt-1.5 ${inputClass}`}
                                />
                                <FieldError message={form.errors.description} />
                            </div>

                            <button type="submit" disabled={form.processing} className={buttonPrimary}>
                                {form.processing ? 'Saving…' : 'Save changes'}
                            </button>
                        </form>
                    </Card>
                )}
            </div>
        </AppLayout>
    );
}
